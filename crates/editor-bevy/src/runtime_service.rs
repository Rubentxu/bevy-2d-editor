//! Extracted runtime-session service (TASK-627, AF-02).
//!
//! This is the service that used to live inside the
//! `editor-sdk-server` binary (`src/bin/editor-sdk-server.rs`):
//! launching a real headless session over a project scene,
//! stepping/running it, querying its causal log and issuing
//! receipts. The binary is now a thin stdio transport over
//! [`RuntimeService`]; the same service is callable in-process
//! from Rust (library tests, hosts) with no second protocol —
//! `dispatch_method(method, params)` takes and returns the same
//! JSON values the wire carries.
//!
//! TASK-627 additions over the extracted behaviour (all additive
//! on the wire; pre-existing requests without the new optional
//! params behave exactly as before):
//!
//! - Every session carries a monotonic `revision` counting
//!   confirmed mutations (step/run/tape ticks actually executed,
//!   input changes, pause changes, single steps). Mutating calls
//!   accept `expected_revision`: a stale value is rejected with
//!   `revision_conflict` (carrying `expected_revision`/
//!   `actual_revision`) and mutates nothing.
//! - Mutating calls accept `idempotency_key`: the first confirmed
//!   execution stores its result (bounded FIFO, 256 keys per
//!   session); a repeat under the same key replays the stored
//!   result with `receipt.idempotent_replay: true` and does not
//!   mutate again. Idempotency is checked before the revision
//!   guard, so a retry after a lost response still replays.
//!   Every confirmed mutation returns `receipt` (+ top-level
//!   `revision`) binding action, key, new revision and tick.
//! - TASK-648 (R24-04): the stored entry also carries the
//!   producing command's identity — action plus normalized
//!   intention arguments, revision precondition excluded. A
//!   repeat replays only the same intention; reusing the key
//!   for another action or other arguments is refused with
//!   `idempotency_conflict` and mutates nothing. The cache is
//!   per-session, so the same key stays usable in any session.
//! - TASK-652 (R24-16): `runtime.step`/`runtime.run` decode
//!   their params at the edge into one shared typed
//!   `AdvanceRequest` (per-operation tick cap; absent input
//!   keeps the held control, an empty object releases it); the
//!   TASK-648 fingerprint derives from that same decode.
//! - TASK-653 (R24-12): reading and executing are separate.
//!   `runtime.inspect` is a read-only query (`&self` over
//!   `session_ref`) that never takes mutable session access;
//!   mutations keep flowing through the typed mutable path
//!   (`session_mut`). The transport metrics (`call_cost`) stay
//!   in the dispatcher (`dispatch_method`), which counts every
//!   successful `runtime.*` dispatch — inspections included —
//!   so two back-to-back inspections observe the same inputs,
//!   tick and revision while the call accounting advances.
//! - TASK-654 (R24-05): `runtime.step`/`runtime.run` and
//!   `runtime.inspect` accept an opt-in `summary: true` that
//!   omits the full-tape `inputs_hash` recomputation from the
//!   snapshot — the frequent unitary-step consumer otherwise
//!   walks the whole tape per call (TASK-651 baseline). The
//!   default response is unchanged (a freshly computed full
//!   fingerprint); a summary snapshot carries
//!   `inputs_hash: null`, `inputs_hash_verified: false` and
//!   `inputs_hash_entries_visited: 0` — never a cached or
//!   verified fingerprint — while a full snapshot reports its
//!   own visited count. `runtime.tape` batches keep the full
//!   snapshot (one recomputation per batch). For advances the
//!   flag is part of the TASK-648 intention fingerprint, so a
//!   stored summary result replays only under `summary: true`.
//! - TASK-670 (R24-15b successor): `runtime.launch` honours
//!   the `simulation_rules_version` the scene declares
//!   (the play-scene/play-window route, TASK-633): the
//!   runner is built at that version's tick (visible as
//!   `tick_dt_secs`/`simulation_rules_version`/
//!   `steps_per_token` in every snapshot and bound into
//!   receipts), an undeclared scene keeps the historical
//!   0.1 s default, and an unknown or non-string id refuses
//!   the launch. Token expansion stays with the caller
//!   (`SimulationRulesVersion::expand_token`), exactly as
//!   play-scene drives it: one 100 ms token is six physics
//!   steps at 60 Hz with a single jump edge.
//! - TASK-674 (R25-04): receipt verification runs under a
//!   verification context (the session's rules version at its
//!   canonical tick duration), contrasted against the live
//!   runner clock, and the presented tick/input counters are
//!   contrasted against the runner's input history. Receipts
//!   now publish `simulation_rules_version` beside
//!   `tick_dt_secs`, and the verify verdict reports the
//!   context and the contrasted counter; two receipts over
//!   identical inputs at different cadences are stale under
//!   each other's clock, never interchangeable. Receipts
//!   issued before this task (no rules-version field, maybe
//!   no metrics block) still read by their tick dt alone.
//! - TASK-647 (R24-03): one `runtime.step`/`runtime.run`
//!   advance confirms atomically — the candidate held input
//!   and the revision bump land together (+1 exactly when the
//!   input changed or at least one tick executed; a stale
//!   `expected_revision` or a pause rejection touches
//!   neither). This is the revision policy the guards
//!   enforce: `expected_revision` (optimistic concurrency,
//!   `revision_conflict` carrying `expected_revision` /
//!   `actual_revision`) is checked after an idempotency
//!   replay and before any mutation — see
//!   [`RuntimeService::dispatch_method`].
//! - TASK-645 (R24-01): receipts keep declaration and proof
//!   apart. `runtime.receipt` publishes the caller-declared
//!   `outcome` verbatim as `declared_outcome` beside a
//!   `derived_validation` recomputed from observed runner
//!   state; `runtime.verify_receipt`'s `valid` attests only
//!   the binding (scene revision + artefact + environment +
//!   inputs hash). A linked (`valid: true`) execution whose
//!   victory assertion failed stays `unverified`; only an
//!   observed win with ticks executed under a current
//!   binding is `accredited`. Steps and tapes never declare
//!   a victory either (see the `runtime.tape` bullet above).
//! - `runtime.pause {paused}` / `runtime.step_once` mirror the
//!   preview `PlaySession` gate: while paused, multi-tick
//!   advances are rejected and one `step_once` advances exactly
//!   one tick with the held input.
//! - `runtime.tape` sends one bounded tape (≤100k single-tick
//!   inputs) in a single call and can wait for the first event of
//!   a kind, bounded by the tape/`max_ticks`. The result reports
//!   the observed event only — never a victory/outcome verdict.
//! - `runtime.inspect` (the shared snapshot) now also reports
//!   `session_kind` (`"headless"`), `level`, `revision`,
//!   `paused`, `held_input`, `focus_entity`, `valid_actions` and
//!   `initial_tick` (declared and materialized placed
//!   instances, observed layers and LogicBinding-carrying
//!   entities as observed at launch — TASK-677).
//! - TASK-677 (R25-07): declaration and materialization of
//!   placed instances are kept apart in `initial_tick`.
//!   `declared_instances` (also published as `instances`)
//!   list what the document declares; `materialized_instances`
//!   and `materialized_entities` count only what the shared
//!   playable projection
//!   (`instance_projection::project_instances_with_diagnostics`,
//!   the preview route) resolved and the runner world
//!   observed at launch — the projected entities are folded
//!   into the launched asset, so a materialized instance is
//!   really present in the headless world. Incomplete
//!   projections surface as `instance_diagnostics` (missing
//!   reference, invalid resolution, missing identity) instead
//!   of vanishing, and `layers` only ever lists layer kinds
//!   observed in the world: layer kinds declared by source
//!   assets that the flat headless loader does not spawn are
//!   named under `unmaterialized_layers`, never announced as
//!   resolved from the document.
//! - TASK-628 (AF-03): `runtime.batch` validated data batch
//!   (≤100 ops, ≤10k cumulative ticks, stop-on-error/cancel,
//!   per-op cost + batch receipt, batch-level guards) and the
//!   per-session `call_cost` (calls + ticks executed) saved on
//!   the session and reported by `runtime.inspect`.
//!   Declared limits carry over from the launcher: placed scene
//!   instances are listed as declared and materialized through
//!   the shared projection (TASK-677), and the synthetic asset
//!   built from a `SceneDocument` spawns no level layers, so
//!   `initial_tick.layers` (observed only) is honestly empty
//!   for this host.
//! - TASK-686 (R25-16): in a `runtime.batch` result, budget
//!   consumed and stop reason are reported separately.
//!   `budget_exceeded` follows consumption alone
//!   (`budget_consumed` > `budget_limit`), even when the
//!   operation that crosses the limit is the last one;
//!   `stop_reason` / `stopped_due_to_budget` name why the loop
//!   actually stopped (`completed` when every requested op ran).
//!   The documented soft per-operation limit is conserved: the
//!   crossing operation always executes whole.
//!
//! # Examples (TASK-669)
//!
//! The runnable examples exercise only demonstrated
//! behaviour: launch/inspect here, an idempotent retry on
//! [`RuntimeService`], and receipt reading on
//! [`RuntimeService::dispatch_method`], where `valid`
//! (linkage) is kept apart from an accredited
//! `derived_validation`. Guarantees go no further than
//! these executions show: the idempotency cache is
//! per-session with a 256-key FIFO window, and
//! `runtime.inspect` mutates no session state (the
//! dispatcher's `call_cost` accounting aside).
//!
//! Launch a session and inspect it twice (TASK-653):
//! both inspections observe the same revision, tick and
//! held input; only the call accounting advances.
//!
//! ```rust
//! use editor_bevy::runtime_service::RuntimeService;
//! use serde_json::json;
//!
//! let dir = std::env::temp_dir().join(format!(
//!     "bevy2d-doc669-inspect-{}-{}",
//!     std::process::id(),
//!     std::time::SystemTime::now()
//!         .duration_since(std::time::UNIX_EPOCH)
//!         .map(|d| d.as_nanos())
//!         .unwrap_or(0)
//! ));
//! let scenes = dir.join("scenes");
//! std::fs::create_dir_all(&scenes).unwrap();
//! let doc = json!({
//!     "version": "0.1",
//!     "scene_id": "doc669",
//!     "name": "Doc669",
//!     "entities": [{
//!         "id": "player", "name": "Player", "components": [
//!             {"type_id": "editor.Name",
//!              "values": {"name": "Player"}},
//!             {"type_id": "editor.Transform2D", "values": {
//!                 "translation": {"x": 0.0, "y": 0.0},
//!                 "rotation": 0.0,
//!                 "scale": {"x": 1.0, "y": 1.0}}},
//!             {"type_id": "game.PlayerController",
//!              "values": {"speed": 200.0, "jump_force": 400.0}}
//!         ]
//!     }]
//! });
//! std::fs::write(scenes.join("a.scene.json"), format!("{doc}\n"))
//!     .unwrap();
//! let params = |value: serde_json::Value| {
//!     value.as_object().expect("params object").clone()
//! };
//! let mut service = RuntimeService::new(Some(dir.clone()));
//! let launched = service
//!     .dispatch_method(
//!         "runtime.launch",
//!         &params(json!({ "path": "scenes/a.scene.json" })),
//!     )
//!     .expect("launch");
//! let session_id = launched["session_id"]
//!     .as_str()
//!     .expect("session id")
//!     .to_string();
//! let first = service
//!     .dispatch_method(
//!         "runtime.inspect",
//!         &params(json!({ "session_id": session_id })),
//!     )
//!     .expect("first inspect");
//! let second = service
//!     .dispatch_method(
//!         "runtime.inspect",
//!         &params(json!({ "session_id": session_id })),
//!     )
//!     .expect("second inspect");
//! // Read-only (TASK-653): same inputs, tick and revision;
//! // only the dispatcher's call accounting advances.
//! assert_eq!(first["revision"], second["revision"]);
//! assert_eq!(first["tick_count"], second["tick_count"]);
//! assert_eq!(first["held_input"], second["held_input"]);
//! assert_eq!(
//!     second["call_cost"]["calls"].as_u64().unwrap(),
//!     first["call_cost"]["calls"].as_u64().unwrap() + 1
//! );
//! std::fs::remove_dir_all(&dir).unwrap();
//! ```

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::adapter_impls::playtest_app::BevyDocumentPlayback;
use editor_application::playtest::{
    EntityIdHint, PlaytestError, ProposeCorrectionError, default_window_radius,
    inspect_replay_document_text, inspect_replay_text, propose_correction_with_service,
    verify_replay_document_text, verify_replay_text,
};
use editor_application::scene_service::{SceneService, SemanticError, parse_scene_document};
use editor_model::SceneDocument;
use editor_model::ids::StableId;
use editor_model::revision::revision_of_bytes;
use editor_model::scene_asset::{SceneAssetDocument, SceneAssetEntity, SceneAssetRole};
use examples_bevy_harness::observability::ReceiptVerificationContext;
use examples_bevy_harness::{
    CausalEvent, EventKind, EventKindFilter, EventQuery, HeadlessOptions, HeadlessRunner,
    RUNTIME_PROTOCOL_VERSION, RUNTIME_STACK_VERSION, ReceiptOutcome, ReceiptTolerances, TickInput,
    ValidationReceipt, current_artefact_id, inputs_hash,
};
use gameplay_runtime::SimulationRulesVersion;
use serde_json::{Map, Value, json};

/// TASK-330: canonical payload caps shared with the MCP
/// server (`editor_model::limits`): 1 MiB documents, 8 MiB
/// replays. The fine per-operation checks below reject with
/// the MCP's exact `invalid_input` messages.
pub const MAX_DOCUMENT_BYTES: usize = editor_model::MAX_DOCUMENT_BYTES;
pub const MAX_REPLAY_BYTES: usize = editor_model::MAX_REPLAY_BYTES;

/// Hard cap for one `runtime.step` call (bounded synchronous advance).
pub const MAX_STEP_TICKS: u64 = 100_000;
/// Hard cap for one `runtime.run` call (the cancellable advance).
pub const MAX_RUN_TICKS: u64 = 100_000_000;
/// Hard cap for one `runtime.tape` call, in single-tick entries.
pub const MAX_TAPE_TICKS: usize = 100_000;
/// Hard cap for one `runtime.batch` call (TASK-628, AF-03): the
/// validated data batch of ordinary session operations executed
/// in Rust in a single host call (no caller code, no Node).
pub const MAX_BATCH_OPS: usize = 100;
/// Cumulative tick budget across one `runtime.batch` call: the
/// loop stops after the first operation that crosses it, so a
/// batch can never smuggle an unbounded advance past the
/// per-operation caps. Ordinary batches are control/data ops;
/// long advances belong to single `runtime.tape`/`runtime.run`
/// calls with their own caps.
///
/// TASK-686: this is a soft limit per operation — the crossing
/// operation executes whole and only then does the loop stop,
/// and only when operations remain. Consumption and stop are
/// reported separately in the batch result: `budget_consumed`
/// (against this limit) and `budget_exceeded` (consumed over
/// the limit, whether or not any operation remained to stop)
/// versus `stop_reason` / `stopped_due_to_budget` (the actual
/// early stop).
pub const MAX_BATCH_TICKS: u64 = 10_000;
/// Retained idempotency keys per session (FIFO eviction).
const MAX_APPLIED_KEYS: usize = 256;

/// TASK-648: one confirmed result kept for idempotent replay,
/// with the identity of the command that produced it (action +
/// normalized intention fingerprint) so a later reuse of the
/// key for a different command can be refused.
struct StoredIdempotentResult {
    action: String,
    fingerprint: String,
    result: Value,
}

/// One launched runtime session.
struct RuntimeSession {
    runner: HeadlessRunner,
    scene_path: String,
    held: TickInput,
    cancelled: Arc<AtomicBool>,
    /// Confirmed-mutation counter (TASK-627): starts at 0, +1 per
    /// confirmed mutating action that actually mutated.
    revision: u64,
    /// Pause gate mirroring the preview `PlaySession` (TASK-627).
    paused: bool,
    /// idempotency_key -> stored confirmed result (with receipt)
    /// and the producing command's identity fingerprint.
    applied: BTreeMap<String, StoredIdempotentResult>,
    applied_order: VecDeque<String>,
    /// Entity the session is "about": PlayerController carrier,
    /// else an entity named Player, else the first entity.
    focus_entity: Option<String>,
    /// TASK-677: placed instance ids DECLARED by the document
    /// at launch (`doc.instances` keys) — declaration only,
    /// never presented as materialization.
    initial_instances: Vec<String>,
    /// TASK-677: declared instances the shared projection
    /// resolved AND whose entities were observed in the runner
    /// world at launch (materialization).
    materialized_instances: Vec<String>,
    /// TASK-677: projected entities observed in the runner
    /// world at launch.
    materialized_entities: usize,
    /// TASK-677: explicit diagnostics for declared instances
    /// that could not be fully materialized (missing reference,
    /// invalid resolution, missing identity), JSON-shaped at
    /// launch from `InstanceProjectionDiagnostic`.
    instance_diagnostics: Vec<Value>,
    /// TASK-677: level-layer kinds OBSERVED in the launched
    /// world. The flat headless loader spawns entities only,
    /// so this stays honestly empty; it is never derived from
    /// the synthetic asset's (empty) layer vector.
    initial_layers: Vec<String>,
    /// TASK-677: layer kinds declared by resolved source
    /// assets that the flat loader did not spawn. Named as
    /// unmaterialized diagnostics info, never as resolved
    /// layers.
    unmaterialized_layers: Vec<String>,
    /// Entities carrying an `editor.LogicBinding` at launch.
    initial_logic_bindings: Vec<String>,
    /// TASK-628 call cost: successful host dispatches against
    /// this session (batch sub-operations count once, as part of
    /// the batch call; the batch result carries the per-op cost).
    confirmed_calls: u64,
    /// TASK-628 call cost: ticks actually executed by those calls.
    ticks_executed_total: u64,
    /// TASK-670: simulation rules version declared by the
    /// launched scene (historical when undeclared); the
    /// runner ticks at its `tick_dt`.
    simulation_rules_version: SimulationRulesVersion,
}

impl RuntimeSession {
    /// TASK-647 (R24-03): confirm one `runtime.step`/`runtime.run`
    /// advance atomically. Applies the candidate held input (when
    /// it differs) and bumps `revision` exactly once when the
    /// action changed the input or executed at least one tick —
    /// so a zero-tick or cancelled-before-first-tick advance with
    /// a new input still versions the change, and an advance with
    /// neither leaves the revision untouched. Callers run the
    /// guard (`check_guard`) and the pause gate before parsing
    /// the candidate, so a stale revision or a paused rejection
    /// never reaches this point and never touches `held`.
    /// `runtime.input` deliberately does not use this: it always
    /// confirms (+1) even when the held value is unchanged.
    fn confirm_advance(&mut self, candidate: Option<TickInput>, ticks_executed: u64) -> bool {
        let input_changed = match candidate {
            Some(candidate) if candidate != self.held => {
                self.held = candidate;
                true
            }
            _ => false,
        };
        if input_changed || ticks_executed > 0 {
            self.revision += 1;
        }
        input_changed
    }
}

/// The extracted persistent-server service: runtime sessions over
/// one optional session root, plus the playtest methods. Lives on
/// the executor thread of its transports; the only shared state
/// is each session's cancel flag, exposed via
/// [`RuntimeService::cancel_flags`] for reader threads that spot
/// an early `runtime.cancel`.
///
/// # Example: idempotent retry (TASK-648)
///
/// Repeating the same intention under the same
/// `idempotency_key` replays the stored receipt without
/// mutating again — the replay wins even under the original
/// `expected_revision`, which is not part of the intention
/// identity. Reusing the key for a different intention is
/// refused with `idempotency_conflict` and mutates nothing.
///
/// ```rust
/// use editor_bevy::runtime_service::RuntimeService;
/// use serde_json::json;
///
/// let dir = std::env::temp_dir().join(format!(
///     "bevy2d-doc669-retry-{}-{}",
///     std::process::id(),
///     std::time::SystemTime::now()
///         .duration_since(std::time::UNIX_EPOCH)
///         .map(|d| d.as_nanos())
///         .unwrap_or(0)
/// ));
/// let scenes = dir.join("scenes");
/// std::fs::create_dir_all(&scenes).unwrap();
/// let doc = json!({
///     "version": "0.1",
///     "scene_id": "doc669",
///     "name": "Doc669",
///     "entities": [{
///         "id": "player", "name": "Player", "components": [
///             {"type_id": "editor.Name",
///              "values": {"name": "Player"}},
///             {"type_id": "editor.Transform2D", "values": {
///                 "translation": {"x": 0.0, "y": 0.0},
///                 "rotation": 0.0,
///                 "scale": {"x": 1.0, "y": 1.0}}},
///             {"type_id": "game.PlayerController",
///              "values": {"speed": 200.0, "jump_force": 400.0}}
///         ]
///     }]
/// });
/// std::fs::write(scenes.join("a.scene.json"), format!("{doc}\n"))
///     .unwrap();
/// let params = |value: serde_json::Value| {
///     value.as_object().expect("params object").clone()
/// };
/// let mut service = RuntimeService::new(Some(dir.clone()));
/// let launched = service
///     .dispatch_method(
///         "runtime.launch",
///         &params(json!({ "path": "scenes/a.scene.json" })),
///     )
///     .expect("launch");
/// let session_id = launched["session_id"]
///     .as_str()
///     .expect("session id")
///     .to_string();
/// let step = json!({
///     "session_id": session_id, "ticks": 2,
///     "input": {"right": true},
///     "idempotency_key": "doc669-retry",
///     "expected_revision": 0
/// });
/// let first = service
///     .dispatch_method("runtime.step", &params(step.clone()))
///     .expect("first step");
/// assert_eq!(first["receipt"]["revision"], json!(1));
/// assert_eq!(first["snapshot"]["tick_count"], json!(2));
/// // Same intention, same key, original revision: a replay,
/// // not a second advance (TASK-648).
/// let repeat = service
///     .dispatch_method("runtime.step", &params(step))
///     .expect("idempotent repeat");
/// assert_eq!(repeat["receipt"]["idempotent_replay"], json!(true));
/// assert_eq!(repeat["revision"], json!(1));
/// assert_eq!(repeat["snapshot"]["tick_count"], json!(2));
/// // Same key, different intention: refused, nothing changes.
/// let conflict = service
///     .dispatch_method(
///         "runtime.step",
///         &params(json!({
///             "session_id": session_id, "ticks": 3,
///             "input": {"right": true},
///             "idempotency_key": "doc669-retry"
///         })),
///     )
///     .expect_err("conflicting reuse");
/// assert_eq!(conflict["code"], json!("idempotency_conflict"));
/// let after = service
///     .dispatch_method(
///         "runtime.inspect",
///         &params(json!({ "session_id": session_id })),
///     )
///     .expect("inspect after conflict");
/// assert_eq!(after["revision"], json!(1));
/// assert_eq!(after["tick_count"], json!(2));
/// std::fs::remove_dir_all(&dir).unwrap();
/// ```
pub struct RuntimeService {
    project_dir: Option<PathBuf>,
    sessions: BTreeMap<String, RuntimeSession>,
    next_session: u64,
    /// This process's one session ChangeSet service (TASK-288):
    /// `playtest.propose_correction` stages into its book instead of
    /// a per-call throwaway.
    change_sets: Arc<editor_application::ChangeSetService>,
}

/// Structured service error in the shared `{code, message}` shape.
pub fn error_value(code: &str, message: String) -> Value {
    json!({ "code": code, "message": message })
}

fn err(code: &str, message: String) -> Value {
    error_value(code, message)
}

fn semantic_err(error: SemanticError) -> Value {
    json!({ "code": error.code(), "message": error.message() })
}

/// TASK-670: the simulation rules version a scene document
/// declares, read from the preserved extension data (the
/// scene JSON top-level `simulation_rules_version` lands
/// there, ADR-0046 rule 2) — the runtime-service mirror of
/// play-scene's `declared_rules_version` over the raw JSON:
/// absent reads as the historical version, a string parses
/// through [`SimulationRulesVersion::parse`], an unknown id
/// or a non-string value refuses the launch before any
/// session exists.
fn declared_rules_version(
    doc: &SceneDocument,
    path: &str,
) -> Result<SimulationRulesVersion, Value> {
    match doc.extension_data.get("simulation_rules_version") {
        None => Ok(SimulationRulesVersion::Historical10Hz),
        Some(Value::String(id)) => SimulationRulesVersion::parse(id)
            .map_err(|diagnostic| err("invalid_input", format!("scene {path}: {diagnostic}"))),
        Some(other) => Err(err(
            "invalid_input",
            format!("scene {path}: simulation_rules_version must be a string id, found {other}"),
        )),
    }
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

/// TASK-654 (R24-05): opt-in summarized snapshot. Absent or
/// null keeps the full response (the historical default);
/// only an explicit boolean selects the mode, anything else
/// is `invalid_input` before any mutation.
fn arg_summary(params: &Map<String, Value>) -> Result<bool, Value> {
    match params.get("summary") {
        None | Some(Value::Null) => Ok(false),
        Some(Value::Bool(summary)) => Ok(*summary),
        _ => Err(err(
            "invalid_input",
            "argument `summary` must be a boolean".to_string(),
        )),
    }
}

fn arg_idempotency_key(params: &Map<String, Value>) -> Result<Option<String>, Value> {
    match params.get("idempotency_key") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) if !text.is_empty() => Ok(Some(text.clone())),
        _ => Err(err(
            "invalid_input",
            "argument `idempotency_key` must be a non-empty string".to_string(),
        )),
    }
}

/// One tick input from a JSON object (`{left, right, jump}` flags).
fn tick_input_from(value: &Value) -> Result<TickInput, Value> {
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

fn parse_tick_input(params: &Map<String, Value>) -> Result<TickInput, Value> {
    match params.get("input") {
        None | Some(Value::Null) => Ok(TickInput::NONE),
        Some(value) => tick_input_from(value),
    }
}

/// TASK-648: semantic value of one tick input, always with all
/// three flags explicit (absent/null flags read as `false` by
/// [`tick_input_from`]).
fn tick_input_value(input: &TickInput) -> Value {
    json!({ "left": input.left, "right": input.right, "jump": input.jump })
}

/// The `input` argument as a typed candidate: `None` when
/// absent/null ("keep the held input"), otherwise the
/// replacement to hold (an empty object decodes to
/// `Some(TickInput::NONE)`, releasing every key).
fn decoded_optional_input(params: &Map<String, Value>) -> Result<Option<TickInput>, Value> {
    match params.get("input") {
        None | Some(Value::Null) => Ok(None),
        Some(value) => tick_input_from(value).map(Some),
    }
}

/// TASK-648: the input argument of an advance as presented:
/// `None` when absent/null ("keep the held input"), otherwise
/// the normalized replacement input.
fn semantic_optional_input(params: &Map<String, Value>) -> Result<Option<Value>, Value> {
    decoded_optional_input(params).map(|input| input.as_ref().map(tick_input_value))
}

/// TASK-652 (R24-16): the two bounded advances share one typed
/// edge decode; only the tick default/requirement and the cap
/// differ per operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AdvanceKind {
    Step,
    Run,
}

impl AdvanceKind {
    fn action(self) -> &'static str {
        match self {
            Self::Step => "runtime.step",
            Self::Run => "runtime.run",
        }
    }

    fn tick_cap(self) -> u64 {
        match self {
            Self::Step => MAX_STEP_TICKS,
            Self::Run => MAX_RUN_TICKS,
        }
    }

    fn cap_noun(self) -> &'static str {
        match self {
            Self::Step => "step",
            Self::Run => "run",
        }
    }
}

/// TASK-652: one `runtime.step`/`runtime.run` request decoded
/// from JSON params at the handler edge. `ticks` is resolved
/// per operation (step defaults to 1, run requires it); the
/// input candidate keeps the absent-vs-neutral distinction
/// (`Ok(None)` keeps the held control, `Ok(Some(_))` replaces
/// it). An input rejection rides inside the request and is
/// surfaced by [`AdvanceRequest::candidate_for`] only after
/// the guard and the pause gate, preserving the TASK-647/648
/// precedence; the cap is validated separately
/// ([`AdvanceRequest::validate_cap`]) so the TASK-648
/// fingerprint below stays cap-free, exactly as before.
struct AdvanceRequest {
    ticks: u64,
    input: Result<Option<TickInput>, Value>,
    /// TASK-654: opt-in summarized snapshot for the result.
    summary: bool,
}

impl AdvanceRequest {
    fn decode(kind: AdvanceKind, params: &Map<String, Value>) -> Result<Self, Value> {
        let ticks = match kind {
            AdvanceKind::Step => arg_u64(params, "ticks")?.unwrap_or(1),
            AdvanceKind::Run => arg_u64(params, "ticks")?
                .ok_or_else(|| err("invalid_input", "argument `ticks` is required".to_string()))?,
        };
        Ok(Self {
            ticks,
            input: decoded_optional_input(params),
            summary: arg_summary(params)?,
        })
    }

    fn validate_cap(&self, kind: AdvanceKind) -> Result<(), Value> {
        if self.ticks > kind.tick_cap() {
            return Err(err(
                "invalid_input",
                format!(
                    "argument `ticks` exceeds the {} cap of {}",
                    kind.cap_noun(),
                    kind.tick_cap()
                ),
            ));
        }
        Ok(())
    }

    /// The candidate replacement for the held input, or the
    /// deferred input rejection.
    fn candidate(&self) -> Result<Option<TickInput>, Value> {
        match &self.input {
            Ok(candidate) => Ok(*candidate),
            Err(error) => Err(error.clone()),
        }
    }

    /// The shared keep-vs-replace decision: the candidate to
    /// confirm afterwards and the effective input to tick with
    /// (the candidate, or the held input when none was given).
    fn candidate_for(&self, held: TickInput) -> Result<(Option<TickInput>, TickInput), Value> {
        let candidate = self.candidate()?;
        Ok((candidate, candidate.unwrap_or(held)))
    }

    /// TASK-648: the normalized intention arguments — the same
    /// `{ticks, input}` the previous per-handler parsing fed
    /// the fingerprint. TASK-654: `summary` rides along
    /// because it shapes the confirmed result a key replays:
    /// a summary result must never replay as a full response
    /// (or the reverse) under the same key.
    fn intention_args(&self) -> Result<Value, Value> {
        let input = self.input.as_ref().map_err(|error| error.clone())?;
        Ok(json!({
            "ticks": self.ticks,
            "input": input.as_ref().map(tick_input_value),
            "summary": self.summary,
        }))
    }
}

/// TASK-648: canonical JSON with every object's keys sorted, so
/// field reordering cannot change an operation's identity.
fn canonicalize_value(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut entries: Vec<(&String, &Value)> = map.iter().collect();
            entries.sort_by(|a, b| a.0.cmp(b.0));
            let mut out = Map::new();
            for (key, entry) in entries {
                out.insert(key.clone(), canonicalize_value(entry));
            }
            Value::Object(out)
        }
        Value::Array(items) => Value::Array(items.iter().map(canonicalize_value).collect()),
        other => other.clone(),
    }
}

/// TASK-648: raw arguments minus the session and the guards,
/// with null-valued keys dropped — the fallback identity for
/// operations this service only reaches inside a batch.
fn raw_intention_args(params: &Map<String, Value>) -> Value {
    let mut out = Map::new();
    for (key, value) in params {
        if matches!(
            key.as_str(),
            "session_id" | "idempotency_key" | "expected_revision"
        ) {
            continue;
        }
        if value.is_null() {
            continue;
        }
        out.insert(key.clone(), value.clone());
    }
    Value::Object(out)
}

/// TASK-648: the normalized intention arguments of one command:
/// the semantic arguments its handler executes (defaults
/// resolved, tick inputs expanded to all three flags) and
/// nothing else — in particular not `session_id` (the cache is
/// per-session) and not the revision precondition
/// (`expected_revision`) or the key itself, which are guards,
/// not intention.
fn intention_args(action: &str, params: &Map<String, Value>) -> Result<Value, Value> {
    match action {
        // TASK-652: the fingerprint intention for both advances
        // is the shared typed request's — same normalized
        // `{ticks, input}` as the handlers execute.
        "runtime.step" => AdvanceRequest::decode(AdvanceKind::Step, params)?.intention_args(),
        "runtime.run" => AdvanceRequest::decode(AdvanceKind::Run, params)?.intention_args(),
        "runtime.input" => Ok(json!({
            "input": semantic_optional_input(params)?
                .unwrap_or_else(|| tick_input_value(&TickInput::NONE)),
        })),
        "runtime.pause" => match params.get("paused") {
            Some(Value::Bool(paused)) => Ok(json!({ "paused": paused })),
            _ => Err(err(
                "invalid_input",
                "argument `paused` must be a boolean".to_string(),
            )),
        },
        "runtime.step_once" => Ok(json!({})),
        "runtime.tape" => {
            let tape = params
                .get("tape")
                .and_then(Value::as_array)
                .ok_or_else(|| {
                    err(
                        "invalid_input",
                        "argument `tape` must be an array of input objects".to_string(),
                    )
                })?;
            let inputs: Vec<Value> = tape
                .iter()
                .map(|entry| tick_input_from(entry).map(|input| tick_input_value(&input)))
                .collect::<Result<Vec<_>, Value>>()?;
            Ok(json!({
                "tape": inputs,
                "max_ticks": arg_u64(params, "max_ticks")?.unwrap_or(tape.len() as u64),
                "wait_for_kind": arg_opt_string(params, "wait_for_kind"),
            }))
        }
        "runtime.batch" => {
            let raw_ops = params.get("ops").and_then(Value::as_array).ok_or_else(|| {
                err(
                    "invalid_input",
                    "argument `ops` must be an array of {method, params} objects".to_string(),
                )
            })?;
            let mut ops = Vec::with_capacity(raw_ops.len());
            for raw in raw_ops {
                let object = raw.as_object().ok_or_else(|| {
                    err("invalid_input", "batch op must be an object".to_string())
                })?;
                let method = object
                    .get("method")
                    .and_then(Value::as_str)
                    .ok_or_else(|| {
                        err("invalid_input", "batch op must name a `method`".to_string())
                    })?;
                let sub = match object.get("params") {
                    None | Some(Value::Null) => Map::new(),
                    Some(Value::Object(map)) => map.clone(),
                    Some(_) => {
                        return Err(err(
                            "invalid_input",
                            "batch op `params` must be an object".to_string(),
                        ));
                    }
                };
                ops.push(json!({
                    "method": method,
                    "args": intention_args(method, &sub)?,
                }));
            }
            Ok(json!({ "ops": ops }))
        }
        _ => Ok(raw_intention_args(params)),
    }
}

/// TASK-648: stable identity of one intended command (action +
/// normalized intention arguments, canonicalized), as stored
/// beside its confirmed result in the per-session cache.
fn operation_fingerprint(action: &str, params: &Map<String, Value>) -> Result<String, Value> {
    let identity = json!({
        "action": action,
        "args": intention_args(action, params)?,
    });
    serde_json::to_string(&canonicalize_value(&identity)).map_err(|error| {
        err(
            "invalid_input",
            format!("operation is not serializable: {error}"),
        )
    })
}

/// TASK-677: the flat `SceneDocument` → `SceneAssetDocument`
/// conversion `runtime.launch` has always built (authored
/// entities only; no layers, relationships or instances).
/// Kept as one helper so the launched asset and the
/// scene-path fallback of the instance resolver share the
/// exact same shape.
fn flat_scene_asset(doc: &SceneDocument, path: &str) -> SceneAssetDocument {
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
    SceneAssetDocument {
        asset_id: doc.scene_id.clone(),
        logical_path: path.to_string(),
        role: SceneAssetRole::Level,
        version: 1,
        entities,
        relationships: Vec::new(),
        exposed_properties: Vec::new(),
        metadata: Default::default(),
        layers: Vec::new(),
        extension_data: Default::default(),
    }
}

/// TASK-677: world name of one projected preview entity — its
/// `editor.Name` component when authored, else its asset-local
/// id (the same fallback the loaders use).
fn projected_entity_name(preview: &crate::instance_projection::PreviewEntity) -> String {
    preview
        .component_values
        .iter()
        .find(|c| c.type_id.to_string() == "editor.Name")
        .and_then(|c| c.values.get("name"))
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| preview.local_id.as_str().to_string())
}

/// TASK-677: one incomplete-projection diagnostic in wire
/// shape, reusing the preview diagnostic's own cause code,
/// detail and warning message.
fn instance_diagnostic_json(
    diagnostic: &crate::instance_projection::InstanceProjectionDiagnostic,
) -> Value {
    json!({
        "instance_id": diagnostic.instance_id.as_str(),
        "asset_ref": diagnostic.asset_ref,
        "local_id": diagnostic.local_id.as_ref().map(|l| l.as_str()),
        "code": diagnostic.cause.code(),
        "detail": diagnostic.cause.detail(),
        "message": diagnostic.warning_message(),
    })
}

fn layer_kind_name(layer: &editor_model::scene_asset::LevelLayer) -> &'static str {
    match layer {
        editor_model::scene_asset::LevelLayer::SceneInstance(_) => "scene_instance",
        editor_model::scene_asset::LevelLayer::Tile(_) => "tile",
        editor_model::scene_asset::LevelLayer::Auto(_) => "auto",
        editor_model::scene_asset::LevelLayer::IntGrid(_) => "int_grid",
    }
}

impl RuntimeService {
    /// A service rooted at `project_dir` (per-request `project_dir`
    /// params still win, as in the pre-extraction server).
    pub fn new(project_dir: Option<PathBuf>) -> Self {
        Self {
            project_dir,
            sessions: BTreeMap::new(),
            next_session: 1,
            change_sets: Arc::new(editor_application::ChangeSetService::new()),
        }
    }

    /// Live cancel flags by session id, for transports whose
    /// reader thread spots `runtime.cancel` early (the sdk-server
    /// stdio reader). Rebuilt per call; sessions are executor-owned.
    pub fn cancel_flags(&self) -> Vec<(String, Arc<AtomicBool>)> {
        self.sessions
            .iter()
            .map(|(id, s)| (id.clone(), Arc::clone(&s.cancelled)))
            .collect()
    }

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
        let service = SceneService::open_project(&project_dir).map_err(|e| semantic_err(e))?;
        let (_info, doc) = service.open(&path).map_err(|e| semantic_err(e))?;
        Ok((doc, project_dir))
    }

    /// TASK-653 (R24-12): read-only session lookup for queries
    /// that produce a snapshot without mutating anything
    /// (`runtime.inspect`). A miss keeps the existing
    /// `not_found` diagnosis and creates no session (`get`,
    /// never `entry`).
    fn session_ref(&self, params: &Map<String, Value>) -> Result<&RuntimeSession, Value> {
        let id = arg_string(params, "session_id")?;
        self.sessions
            .get(&id)
            .ok_or_else(|| err("not_found", format!("runtime session not found: {id}")))
    }

    /// Mutable session lookup: the only path mutations take
    /// (execution, guards, receipts).
    fn session_mut(&mut self, params: &Map<String, Value>) -> Result<&mut RuntimeSession, Value> {
        let id = arg_string(params, "session_id")?;
        self.sessions
            .get_mut(&id)
            .ok_or_else(|| err("not_found", format!("runtime session not found: {id}")))
    }

    fn snapshot_json(session: &RuntimeSession, summary: bool) -> Value {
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
        // TASK-677: `instances` keeps its historical declared
        // meaning; `declared_instances` spells it out beside
        // the materialized view.
        let declared_instances = session.initial_instances.clone();
        // TASK-203: product match state (score/outcome) from the
        // shared runtime, additive fields — positions-only snapshot
        // consumers are unaffected.
        let match_state = runner.match_state();
        let mut out = json!({
            "session_id": "",
            "session_kind": crate::runtime_inspect::SESSION_KIND_HEADLESS,
            "level": session.scene_path,
            "scene_path": session.scene_path,
            "tick_count": runner.tick_count(),
            "revision": session.revision,
            "paused": session.paused,
            "held_input": {
                "left": session.held.left,
                "right": session.held.right,
                "jump": session.held.jump,
            },
            "focus_entity": session.focus_entity,
            // TASK-628: saved revision (above) + call cost accrue
            // per session; the user-visible agent operation can be
            // priced after the fact from the snapshot alone.
            "call_cost": {
                "calls": session.confirmed_calls,
                "ticks_executed": session.ticks_executed_total,
            },
            "valid_actions": crate::runtime_inspect::valid_actions(session.paused),
            "initial_tick": {
                "tick_count": 0,
                "instances": declared_instances,
                "declared_instances": session.initial_instances,
                "materialized_instances": session.materialized_instances,
                "materialized_entities": session.materialized_entities,
                "instance_diagnostics": session.instance_diagnostics,
                "layers": session.initial_layers,
                "unmaterialized_layers": session.unmaterialized_layers,
                "logic_bindings": session.initial_logic_bindings,
            },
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
            "tick_dt_secs": runner.tick_dt().as_secs_f32(),
            // TASK-670: the rules the session actually runs
            // under, declared by the scene at launch.
            "simulation_rules_version": session.simulation_rules_version.id(),
            "steps_per_token": session.simulation_rules_version.steps_per_100ms(),
            "total_events": metrics.total_events,
            "events_truncated": metrics.truncated,
            "entities": entities,
        });
        if summary {
            // TASK-654 (R24-05): the summary never computes the
            // fingerprint — it reports no visited entries and
            // never presents a hash (fresh, cached or otherwise)
            // as verified. Tick/revision/held state above stay
            // current; only the tape fingerprint is omitted.
            out["inputs_hash"] = Value::Null;
            out["inputs_hash_verified"] = json!(false);
            out["inputs_hash_entries_visited"] = json!(0);
        } else {
            out["inputs_hash"] = json!(inputs_hash(runner.inputs()));
            out["inputs_hash_verified"] = json!(true);
            out["inputs_hash_entries_visited"] = json!(runner.inputs().len());
        }
        out
    }

    fn snapshot_for(id: &str, session: &RuntimeSession, summary: bool) -> Value {
        let mut out = Self::snapshot_json(session, summary);
        out["session_id"] = json!(id);
        out
    }

    /// TASK-627 guard, checked before any mutation: an
    /// idempotency replay wins first (retry safety), then the
    /// optimistic revision check. `Some(result)` = replay this
    /// stored confirmed result instead of executing.
    ///
    /// TASK-648 (R24-04): a stored key replays ONLY the same
    /// intention — same action with the same normalized
    /// arguments (see [`operation_fingerprint`]), revision
    /// precondition excluded. Reusing the key for another
    /// command (different action or different arguments) is an
    /// `idempotency_conflict` and mutates nothing; the cache is
    /// per-session, so another session may use the same key for
    /// any intention. Arguments that do not even parse cannot
    /// be the stored intention, so they conflict too.
    fn check_guard(
        session: &RuntimeSession,
        params: &Map<String, Value>,
        action: &str,
    ) -> Result<Option<Value>, Value> {
        if let Some(key) = arg_idempotency_key(params)? {
            if let Some(stored) = session.applied.get(&key) {
                let incoming = operation_fingerprint(action, params);
                if matches!(&incoming, Ok(fingerprint) if *fingerprint == stored.fingerprint) {
                    let mut replay = stored.result.clone();
                    replay["receipt"]["idempotent_replay"] = json!(true);
                    return Ok(Some(replay));
                }
                return Err(json!({
                    "code": "idempotency_conflict",
                    "message": format!(
                        "idempotency key `{key}` was already confirmed for \
                         `{}` in this session; refusing `{action}` under the same key",
                        stored.action
                    ),
                    "idempotency_key": key,
                    "stored_action": stored.action,
                    "requested_action": action,
                }));
            }
        }
        if let Some(expected) = arg_u64(params, "expected_revision")? {
            if expected != session.revision {
                return Err(json!({
                    "code": "revision_conflict",
                    "message": format!(
                        "stale revision: expected {expected}, actual {}",
                        session.revision
                    ),
                    "expected_revision": expected,
                    "actual_revision": session.revision,
                }));
            }
        }
        Ok(None)
    }

    /// Stamp the confirmed-action receipt onto `result`, mirror
    /// the revision at top level, and (when keyed) store the
    /// result for idempotent replay. Callers bump
    /// `session.revision` first when the action mutated.
    ///
    /// TASK-648: beside the result, the cache stores the
    /// operation's action + normalized intention fingerprint
    /// (see [`operation_fingerprint`]) so `check_guard` can tell
    /// a retry of the same intention from reuse of the key for
    /// another command.
    fn confirm(
        session: &mut RuntimeSession,
        params: &Map<String, Value>,
        action: &str,
        mut result: Value,
    ) -> Result<Value, Value> {
        let key = arg_idempotency_key(params)?;
        let receipt = json!({
            "action": action,
            "idempotency_key": key,
            "revision": session.revision,
            "tick_count": session.runner.tick_count(),
        });
        result["receipt"] = receipt;
        result["revision"] = json!(session.revision);
        if let Some(key) = &key {
            // The command executed, so its intention parses; the
            // raw-args fallback only guards the invariant.
            let fingerprint = operation_fingerprint(action, params).unwrap_or_else(|_| {
                let identity = json!({ "action": action, "args": raw_intention_args(params) });
                serde_json::to_string(&canonicalize_value(&identity)).unwrap_or_default()
            });
            if !session.applied.contains_key(key) {
                session.applied_order.push_back(key.clone());
                while session.applied_order.len() > MAX_APPLIED_KEYS {
                    if let Some(old) = session.applied_order.pop_front() {
                        session.applied.remove(&old);
                    }
                }
            }
            session.applied.insert(
                key.clone(),
                StoredIdempotentResult {
                    action: action.to_string(),
                    fingerprint,
                    result: result.clone(),
                },
            );
        }
        Ok(result)
    }

    fn reject_if_paused(session: &RuntimeSession, action: &str) -> Result<(), Value> {
        if session.paused {
            return Err(err(
                "invalid_input",
                format!(
                    "session is paused: `{action}` is not a valid action now; \
                     advance one tick with `runtime.step_once` or resume with \
                     `runtime.pause` {{\"paused\": false}}"
                ),
            ));
        }
        Ok(())
    }

    fn runtime_launch(&mut self, params: &Map<String, Value>) -> Result<Value, Value> {
        let (doc, dir) = self.open_scene(params)?;
        let path = arg_string(params, "path")?;
        // TASK-670: the scene's declared sim-rules set the
        // runner tick (play-scene's `with_tick_dt` route);
        // an unknown declaration refuses the launch here,
        // before any session or runner exists.
        let simulation_rules_version = declared_rules_version(&doc, &path)?;
        // TASK-677: authored entities go through the one flat
        // conversion; declared instances are materialized
        // below through the shared playable projection and
        // folded into this same asset, so the runner world
        // really contains what the snapshot later calls
        // materialized.
        let mut asset = flat_scene_asset(&doc, &path);
        let entity_count = doc.entities.len();
        // TASK-627 initial-tick metadata, observed from the
        // document at launch (before any tick runs).
        let has_component = |e: &editor_model::document::Entity, type_id: &str| {
            e.components
                .iter()
                .any(|c| c.type_id.to_string() == type_id)
        };
        let focus_entity = doc
            .entities
            .iter()
            .find(|e| has_component(e, "game.PlayerController"))
            .or_else(|| doc.entities.iter().find(|e| e.name == "Player"))
            .or_else(|| doc.entities.iter().next())
            .map(|e| e.name.clone());
        let initial_logic_bindings: Vec<String> = doc
            .entities
            .iter()
            .filter(|e| has_component(e, "editor.LogicBinding"))
            .map(|e| e.name.clone())
            .collect();
        // TASK-677 (declaration): the instance ids the
        // document declares. Declaration alone never implies
        // materialization — see `materialized_instances`.
        let initial_instances: Vec<String> =
            doc.instances.keys().map(|id| id.to_string()).collect();
        // TASK-677 (materialization): resolve each declared
        // instance's source asset from the project store (the
        // asset-body route first, then a scene-path reference
        // through the same flat conversion as the launched
        // asset) and run the preview's own playable projection
        // with diagnostics — the exact route `rebuild_preview_world`
        // spawns from. Unresolvable constructions stay absent
        // from the map, so the projection itself reports them
        // as `missing_reference` diagnostics.
        let asset_service = SceneService::open_project(&dir).map_err(|e| semantic_err(e))?;
        let mut resolved_assets: BTreeMap<String, SceneAssetDocument> = BTreeMap::new();
        for instance in doc.instances.values() {
            let asset_ref = instance.asset_ref.as_str().to_string();
            if resolved_assets.contains_key(&asset_ref) {
                continue;
            }
            if let Ok((_info, source)) = asset_service.open_scene_asset(&asset_ref) {
                resolved_assets.insert(asset_ref, source);
            } else if let Ok((_info, scene_doc)) = asset_service.open(&asset_ref) {
                resolved_assets.insert(asset_ref.clone(), flat_scene_asset(&scene_doc, &asset_ref));
            }
        }
        let resolver = |asset_ref: &crate::scene_asset::AssetReference| {
            resolved_assets.get(asset_ref.as_str()).cloned()
        };
        let (projected, projection_diagnostics) =
            crate::instance_projection::project_instances_with_diagnostics(&doc, &resolver);
        let instance_diagnostics: Vec<Value> = projection_diagnostics
            .iter()
            .map(instance_diagnostic_json)
            .collect();
        // Fold every projected entity into the launched asset:
        // the headless loader spawns from `entities`, so this is
        // what puts materialized instances into the runner
        // world (and into its scene revision).
        let mut projected_names: Vec<(String, String)> = Vec::new();
        for preview in &projected {
            let name = projected_entity_name(preview);
            projected_names.push((preview.stable_id.as_str().to_string(), name.clone()));
            asset.entities.push(SceneAssetEntity {
                local_id: editor_model::ids::SceneAssetLocalId::new(
                    preview.stable_id.as_str().to_string(),
                ),
                local_path: preview.local_id.as_str().to_string(),
                name,
                components: preview.component_values.clone(),
                extension_data: Default::default(),
            });
        }
        // Layer kinds declared by resolved source assets. The
        // flat loader spawns entities only, so these layers are
        // NOT in the world: they are reported as
        // `unmaterialized_layers`, never as resolved layers.
        let mut unmaterialized_layers: Vec<String> = Vec::new();
        for instance in doc.instances.values() {
            if let Some(source) = resolved_assets.get(instance.asset_ref.as_str()) {
                for layer in &source.layers {
                    let kind = layer_kind_name(layer).to_string();
                    if !unmaterialized_layers.contains(&kind) {
                        unmaterialized_layers.push(kind);
                    }
                }
            }
        }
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
                tick_dt_secs: simulation_rules_version.tick_dt_secs(),
                jump_enabled,
                ..HeadlessOptions::default()
            },
        );
        // TASK-677 (observation): materialization is only
        // claimed for what the launched world actually shows.
        // The runner snapshot is entity-keyed, so an instance
        // counts as materialized when at least one of its
        // projected entities is present by name in the world
        // at tick 0.
        let observed_names: BTreeSet<String> = runner.snapshot().entities.keys().cloned().collect();
        let materialized_instances: Vec<String> = doc
            .instances
            .values()
            .filter(|instance| {
                projected_names.iter().any(|(stable_id, name)| {
                    instance
                        .id_map
                        .values()
                        .any(|sid| sid.as_str() == stable_id.as_str())
                        && observed_names.contains(name)
                })
            })
            .map(|instance| instance.instance_id.as_str().to_string())
            .collect();
        let materialized_entities = projected_names
            .iter()
            .filter(|(_stable_id, name)| observed_names.contains(name))
            .count();
        // TASK-677: layers are announced only when observed in
        // the world. The flat loader spawns no layers and the
        // world snapshot carries no layer channel, so the
        // observed list is empty by observation — deliberately
        // NOT derived from the synthetic asset's layer vector
        // (always empty), which said nothing about the world.
        let initial_layers: Vec<String> = Vec::new();
        let session_id = format!("runtime-{}", self.next_session);
        self.next_session += 1;
        let session = RuntimeSession {
            runner,
            scene_path: path,
            held: TickInput::NONE,
            cancelled: Arc::new(AtomicBool::new(false)),
            revision: 0,
            paused: false,
            applied: BTreeMap::new(),
            applied_order: VecDeque::new(),
            focus_entity,
            initial_instances,
            materialized_instances,
            materialized_entities,
            instance_diagnostics,
            initial_layers,
            unmaterialized_layers,
            initial_logic_bindings,
            confirmed_calls: 0,
            ticks_executed_total: 0,
            simulation_rules_version,
        };
        // TASK-654: launch keeps the full snapshot (empty tape).
        let snapshot = Self::snapshot_for(&session_id, &session, false);
        self.sessions.insert(session_id.clone(), session);
        Ok(json!({
            "session_id": session_id,
            "session_kind": crate::runtime_inspect::SESSION_KIND_HEADLESS,
            "revision": 0,
            "entity_count": entity_count,
            "snapshot": snapshot,
        }))
    }

    fn runtime_step(&mut self, params: &Map<String, Value>) -> Result<Value, Value> {
        self.runtime_advance(AdvanceKind::Step, params)
    }

    fn runtime_run(&mut self, params: &Map<String, Value>) -> Result<Value, Value> {
        self.runtime_advance(AdvanceKind::Run, params)
    }

    /// TASK-652: the shared bounded advance behind
    /// `runtime.step`/`runtime.run`. The typed request is
    /// decoded at the edge (ticks + per-operation cap first,
    /// before the session lookup, as both handlers did); its
    /// input rejection surfaces only after the guard and the
    /// pause gate, so a stale revision, a stored idempotency
    /// key or a paused rejection still wins over a malformed
    /// input and never touches `held` (TASK-647/648). Step
    /// executes exactly the requested ticks; run resets the
    /// cancel flag and stops when it is raised.
    fn runtime_advance(
        &mut self,
        kind: AdvanceKind,
        params: &Map<String, Value>,
    ) -> Result<Value, Value> {
        let action = kind.action();
        let request = AdvanceRequest::decode(kind, params)?;
        request.validate_cap(kind)?;
        let id = arg_string(params, "session_id")?;
        let session = self.session_mut(params)?;
        if let Some(replay) = Self::check_guard(session, params, action)? {
            return Ok(replay);
        }
        Self::reject_if_paused(session, action)?;
        let (candidate, held) = request.candidate_for(session.held)?;
        let executed = match kind {
            AdvanceKind::Step => {
                for _ in 0..request.ticks {
                    session.runner.tick(held);
                }
                request.ticks
            }
            AdvanceKind::Run => {
                session.cancelled.store(false, Ordering::SeqCst);
                let flag = Arc::clone(&session.cancelled);
                let mut executed: u64 = 0;
                while executed < request.ticks {
                    if flag.load(Ordering::SeqCst) {
                        break;
                    }
                    session.runner.tick(held);
                    executed += 1;
                }
                executed
            }
        };
        session.confirm_advance(candidate, executed);
        let result = match kind {
            AdvanceKind::Step => json!({
                "snapshot": Self::snapshot_for(&id, session, request.summary)
            }),
            AdvanceKind::Run => json!({
                "ticks_requested": request.ticks,
                "ticks_executed": executed,
                "cancelled": executed < request.ticks,
                "snapshot": Self::snapshot_for(&id, session, request.summary),
            }),
        };
        Self::confirm(session, params, action, result)
    }

    fn runtime_input(&mut self, params: &Map<String, Value>) -> Result<Value, Value> {
        let held = parse_tick_input(params)?;
        let session = self.session_mut(params)?;
        if let Some(replay) = Self::check_guard(session, params, "runtime.input")? {
            return Ok(replay);
        }
        session.held = held;
        session.revision += 1;
        let result = json!({
            "left": held.left,
            "right": held.right,
            "jump": held.jump,
        });
        Self::confirm(session, params, "runtime.input", result)
    }

    /// TASK-627: pause/resume gate (mirrors the preview
    /// `PlaySession.paused`). Confirming the same state again is
    /// still a confirmed action and bumps the revision, unless it
    /// replays under a previously seen idempotency key.
    fn runtime_pause(&mut self, params: &Map<String, Value>) -> Result<Value, Value> {
        let paused = match params.get("paused") {
            Some(Value::Bool(b)) => *b,
            _ => {
                return Err(err(
                    "invalid_input",
                    "argument `paused` must be a boolean".to_string(),
                ));
            }
        };
        let session = self.session_mut(params)?;
        if let Some(replay) = Self::check_guard(session, params, "runtime.pause")? {
            return Ok(replay);
        }
        session.paused = paused;
        session.revision += 1;
        let result = json!({ "paused": paused });
        Self::confirm(session, params, "runtime.pause", result)
    }

    /// TASK-627: advance exactly one tick while paused (the
    /// service mirror of the preview's consumed one-step request).
    fn runtime_step_once(&mut self, params: &Map<String, Value>) -> Result<Value, Value> {
        let id = arg_string(params, "session_id")?;
        let session = self.session_mut(params)?;
        if let Some(replay) = Self::check_guard(session, params, "runtime.step_once")? {
            return Ok(replay);
        }
        if !session.paused {
            return Err(err(
                "invalid_input",
                "runtime.step_once requires a paused session: use runtime.step \
                 for a bounded advance, or runtime.pause {\"paused\": true} first"
                    .to_string(),
            ));
        }
        let held = session.held;
        session.runner.tick(held);
        session.revision += 1;
        let result = json!({ "snapshot": Self::snapshot_for(&id, session, false) });
        Self::confirm(session, params, "runtime.step_once", result)
    }

    /// TASK-627 (AC2): one bounded tape in a single call — the
    /// replacement for the sonda pattern of one `runtime.step`
    /// call per tape token. Each entry is one tick's input.
    /// `max_ticks` bounds execution to a prefix of the tape
    /// (default: the whole tape). With `wait_for_kind`, execution
    /// stops at the first tick producing an event of that kind;
    /// `timed_out` reports exhausting the bound without one. The
    /// result observes events only: it never declares a
    /// victory/outcome (match state stays in the snapshot).
    fn runtime_tape(&mut self, params: &Map<String, Value>) -> Result<Value, Value> {
        let tape = params
            .get("tape")
            .and_then(Value::as_array)
            .ok_or_else(|| {
                err(
                    "invalid_input",
                    "argument `tape` must be an array of input objects".to_string(),
                )
            })?;
        if tape.len() > MAX_TAPE_TICKS {
            return Err(err(
                "invalid_input",
                format!(
                    "argument `tape` has {} entries, over the {MAX_TAPE_TICKS} entry cap",
                    tape.len()
                ),
            ));
        }
        if tape.is_empty() {
            return Err(err(
                "invalid_input",
                "argument `tape` must not be empty".to_string(),
            ));
        }
        let bound = arg_u64(params, "max_ticks")?.unwrap_or(tape.len() as u64);
        if bound == 0 || bound > tape.len() as u64 {
            return Err(err(
                "invalid_input",
                format!(
                    "argument `max_ticks` must be between 1 and the tape length {}, got {bound}",
                    tape.len()
                ),
            ));
        }
        let wait_kind = match arg_opt_string(params, "wait_for_kind") {
            Some(name) => Some(EventKindFilter::parse(&name).ok_or_else(|| {
                err(
                    "invalid_input",
                    format!("argument `wait_for_kind` is not a known event kind: {name}"),
                )
            })?),
            None => None,
        };
        // Parse every entry up front: a malformed tape must not
        // half-execute before failing.
        let inputs: Vec<TickInput> = tape
            .iter()
            .map(tick_input_from)
            .collect::<Result<Vec<_>, Value>>()?;
        let id = arg_string(params, "session_id")?;
        let session = self.session_mut(params)?;
        if let Some(replay) = Self::check_guard(session, params, "runtime.tape")? {
            return Ok(replay);
        }
        Self::reject_if_paused(session, "runtime.tape")?;
        let start_tick = session.runner.tick_count();
        let mut executed: u64 = 0;
        let mut matched: Option<Value> = None;
        for input in inputs.iter().take(bound as usize) {
            session.runner.tick(*input);
            session.held = *input;
            executed += 1;
            if let Some(kind) = wait_kind {
                let query = EventQuery {
                    entity: None,
                    kind: Some(kind),
                    tick_from: Some(start_tick),
                    tick_to: Some(start_tick + executed - 1),
                    offset: 0,
                    limit: 1,
                };
                let page = session.runner.query_events(&query);
                if let Some(event) = page.events.first() {
                    // Clone the event JSON before the borrow ends.
                    let found = Self::event_json(event);
                    matched = Some(found);
                    break;
                }
            }
        }
        if executed > 0 {
            session.revision += 1;
        }
        let event_found = matched.is_some();
        let result = json!({
            "ticks_requested": bound,
            "ticks_executed": executed,
            "event_found": event_found,
            "matched_event": matched,
            "timed_out": wait_kind.is_some() && !event_found,
            // TASK-654: tape batches keep the full snapshot —
            // one recomputation per batch, not per tick.
            "snapshot": Self::snapshot_for(&id, session, false),
        });
        Self::confirm(session, params, "runtime.tape", result)
    }

    /// TASK-653 (R24-12): read-only inspection. Takes `&self`
    /// and the shared `session_ref` lookup, so producing the
    /// snapshot never requires mutable access to the session.
    /// The `call_cost` transport metrics are not updated here:
    /// they belong to the dispatcher (`dispatch_method`), which
    /// counts this successful dispatch after the snapshot has
    /// been taken — hence successive inspections report the
    /// same inputs/tick/revision with calls advancing by one.
    /// TASK-654 (R24-05): `summary: true` inspects without
    /// walking the tape (see [`Self::snapshot_json`]); the
    /// default keeps the freshly computed full fingerprint.
    fn runtime_inspect(&self, params: &Map<String, Value>) -> Result<Value, Value> {
        let id = arg_string(params, "session_id")?;
        let session = self.session_ref(params)?;
        let summary = arg_summary(params)?;
        Ok(Self::snapshot_for(&id, session, summary))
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
    ///
    /// TASK-645 (R24-01): the caller-declared `outcome` is NOT a
    /// demonstrated victory — it is published as-is (`outcome` /
    /// `declared_outcome`) alongside a separate `derived_validation`
    /// computed from observed runner state (see
    /// [`Self::derived_validation`]). A declared `"passed"` with
    /// zero ticks or no observed win stays `unverified` there.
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
        let rules_version = session.simulation_rules_version;
        let receipt = session.runner.receipt(outcome);
        Ok(Self::receipt_json(
            &id,
            &receipt,
            &session.runner,
            rules_version,
        ))
    }

    /// TASK-645: parse the declared outcome exactly as presented
    /// in a receipt (`"passed"` or `{"failed": detail}` — the
    /// historical wire forms issued by [`Self::receipt_json`]).
    /// Anything else (including a pre-TASK-645 receipt without
    /// the field) yields `None`: the declaration is preserved
    /// verbatim for publication, never reconstructed.
    fn parse_declared_outcome(value: &Value) -> Option<ReceiptOutcome> {
        match value {
            Value::String(text) if text == "passed" => Some(ReceiptOutcome::Passed),
            Value::Object(map) => map
                .get("failed")
                .and_then(Value::as_str)
                .map(|detail| ReceiptOutcome::Failed(detail.to_string())),
            _ => None,
        }
    }

    /// TASK-645: validation derived from assertions observed on
    /// the live runner — published separately from both the
    /// binding verdict (`valid`) and the declared outcome.
    /// `accredited` requires an observed victory (match outcome
    /// `win`) with at least one executed tick under a current
    /// binding; a terminal lose is `refuted`; anything else
    /// (still playing, zero ticks, stale binding) is
    /// `unverified`. Client-presented derivations are never
    /// trusted: this is always recomputed from the session.
    fn derived_validation(runner: &HeadlessRunner, binding_valid: bool) -> Value {
        let outcome = runner.match_outcome();
        let observed_outcome = outcome.as_str();
        let ticks_executed = runner.tick_count();
        let assertions = json!([
            {
                "name": "ticks_executed_positive",
                "satisfied": ticks_executed > 0,
                "observed": ticks_executed,
            },
            {
                "name": "observed_victory",
                "satisfied": observed_outcome == "win",
                "observed": observed_outcome,
            },
        ]);
        let (status, reason) = if !binding_valid {
            (
                "unverified",
                "receipt binding is stale; a non-current receipt accredits nothing".to_string(),
            )
        } else if ticks_executed == 0 {
            (
                "unverified",
                "zero ticks executed; nothing was observed".to_string(),
            )
        } else if observed_outcome == "win" {
            (
                "accredited",
                "observed victory (match outcome win) with ticks executed".to_string(),
            )
        } else if outcome.is_terminal() {
            (
                "refuted",
                format!("observed terminal outcome {observed_outcome} contradicts victory"),
            )
        } else {
            (
                "unverified",
                "no observed victory assertion satisfied (match still playing)".to_string(),
            )
        };
        json!({
            "status": status,
            "observed_outcome": observed_outcome,
            "ticks_executed": ticks_executed,
            "assertions": assertions,
            "reason": reason,
        })
    }

    fn receipt_json(
        session_id: &str,
        receipt: &ValidationReceipt,
        runner: &HeadlessRunner,
        simulation_rules_version: SimulationRulesVersion,
    ) -> Value {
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
            // TASK-674: the rules version whose canonical
            // duration `tick_dt_secs` is, bound beside it so a
            // receipt cannot drift to another cadence silently.
            "simulation_rules_version": simulation_rules_version.id(),
            "tolerances": {
                "position": receipt.tolerances.position,
                "analytic": receipt.tolerances.analytic,
            },
            "ticks_executed": receipt.ticks_executed,
            "outcome": outcome,
            "declared_outcome": outcome.clone(),
            "derived_validation": Self::derived_validation(runner, true),
            "metrics": {
                "ticks_executed": receipt.metrics.ticks_executed,
                "inputs_applied": receipt.metrics.inputs_applied,
                "total_events": receipt.metrics.total_events,
                "events_by_kind": by_kind,
                "entities_despawned": receipt.metrics.entities_despawned,
                "truncated": receipt.metrics.truncated,
            },
            "binding": "scene_revision + artefact_id + runtime_version + protocol_version + simulation_rules_version + tick_dt_secs + tolerances + inputs_hash + inputs_counter",
        })
    }

    /// TASK-197: verify a client-presented receipt (as issued by
    /// `runtime.receipt`) against this session's current identity.
    /// `valid:true` only when revision/inputs/tolerances/artefact/
    /// environment all match; otherwise `valid:false` with the
    /// explicit stale reason — never a PASS.
    ///
    /// TASK-645 (R24-01): `valid` attests ONLY that binding
    /// (vigencia). The outcome declared in the presented receipt
    /// is echoed as `declared_outcome` exactly as presented
    /// (`null` when absent/unrecognised, as in pre-TASK-645
    /// receipts), and any demonstrated victory is published
    /// separately as `derived_validation`, recomputed from the
    /// live session's observed assertions — never from the
    /// presented receipt, and never while the binding is stale.
    /// See the runnable receipt example on
    /// [`RuntimeService::dispatch_method`].
    ///
    /// TASK-674 (R25-04): verification runs under a
    /// [`ReceiptVerificationContext`] built from this session's
    /// declared rules version and contrasted against the live
    /// runner tick; the presented `simulation_rules_version`
    /// (when present) and tick dt must match that canonical
    /// clock, and the presented tick/input counters must match
    /// the runner's input history. A receipt from another
    /// cadence — identical inputs, different tick — is stale
    /// (`valid:false`, `derived_validation` unverified), and
    /// the verdict reports the context and counters it
    /// contrasted. Historical receipts without the rules
    /// version or counters still read by their tick dt.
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
        // TASK-645: preserve the outcome exactly as declared in
        // the presented receipt; absent/unrecognised stays null
        // (historical receipts without the field keep verifying).
        let declared_value = presented
            .get("outcome")
            .cloned()
            .filter(|value| Self::parse_declared_outcome(value).is_some())
            .unwrap_or(Value::Null);
        let declared = Self::parse_declared_outcome(&declared_value);
        // TASK-674: the presented rules version, when present
        // (pre-TASK-674 receipts omit it and read by tick dt
        // alone). A non-string is malformed input; an unknown
        // or foreign id is a stale binding, decided below.
        let presented_rules_version: Option<String> =
            match presented.get("simulation_rules_version") {
                None | Some(Value::Null) => None,
                Some(Value::String(id)) => Some(id.clone()),
                Some(_) => {
                    return Err(err(
                        "invalid_input",
                        "receipt.simulation_rules_version must be a string".to_string(),
                    ));
                }
            };
        let session = self.session_mut(params)?;
        let runner = &session.runner;
        // TASK-674: the verification context of this session,
        // contrasted against the live runner clock before any
        // verdict is trusted under it.
        let context = ReceiptVerificationContext::new(session.simulation_rules_version);
        let context_reason: Option<String> = if context.tick_dt != runner.tick_dt() {
            Some(format!(
                "stale receipt: verification context tick dt {}s \
                 (canonical for {}) does not match runner tick dt {}s; \
                 refusing to accredit under a non-canonical clock",
                context.tick_dt.as_secs_f32(),
                context.simulation_rules_version.id(),
                runner.tick_dt().as_secs_f32()
            ))
        } else {
            None
        };
        let presented_reason: Option<String> = presented_rules_version.as_deref().and_then(|id| {
            match SimulationRulesVersion::parse(id) {
                Err(diagnostic) => Some(format!("stale receipt: {diagnostic}")),
                Ok(version) if version != session.simulation_rules_version => Some(format!(
                    "stale receipt: simulation rules version mismatch \
                             (receipt {}, current {}); \
                             evidence issued under other simulation rules must not be reused",
                    version.id(),
                    session.simulation_rules_version.id()
                )),
                Ok(_) => None,
            }
        });
        // TASK-674: presented counters are carried into the
        // candidate so the verdict contrasts them against the
        // input history; absent counters keep the live
        // runner's values, so historical receipts without
        // them still read.
        let presented_ticks_executed = match presented.get("ticks_executed") {
            None | Some(Value::Null) => runner.tick_count(),
            Some(value) => value.as_u64().ok_or_else(|| {
                err(
                    "invalid_input",
                    "receipt.ticks_executed must be a non-negative integer".to_string(),
                )
            })?,
        };
        let mut candidate_metrics = runner.metrics();
        if let Some(metrics) = presented.get("metrics") {
            let counter = |key: &str| -> Result<Option<u64>, Value> {
                match metrics.get(key) {
                    None | Some(Value::Null) => Ok(None),
                    Some(value) => value.as_u64().map(Some).ok_or_else(|| {
                        err(
                            "invalid_input",
                            format!("receipt.metrics.{key} must be a non-negative integer"),
                        )
                    }),
                }
            };
            if let Some(value) = counter("inputs_applied")? {
                candidate_metrics.inputs_applied = value;
            }
            if let Some(value) = counter("ticks_executed")? {
                candidate_metrics.ticks_executed = value;
            }
        }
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
            ticks_executed: presented_ticks_executed,
            metrics: candidate_metrics,
            // TASK-645: the candidate's outcome is not part of
            // `verify_bound` and must never surface as a verdict;
            // carry the presented declaration (or an internal
            // undeclared marker) instead of reconstructing Passed.
            outcome: declared
                .clone()
                .unwrap_or_else(|| ReceiptOutcome::Failed("undeclared".to_string())),
        };
        // TASK-674: a context that does not match the runner
        // clock is stale before anything is trusted; then the
        // context-bound verification contrasts the receipt's
        // tick dt (canonical for the context) and counters
        // against this session; a presented rules version that
        // is unknown or foreign corroborates last, so an
        // inconsistent receipt (tick edited to this cadence,
        // version left behind) is still stale.
        let verdict = match context_reason {
            Some(reason) => Err(reason),
            None => candidate
                .verify_bound_with_context(
                    runner.scene_revision(),
                    runner.inputs(),
                    ReceiptTolerances::default(),
                    &current_artefact_id(),
                    RUNTIME_STACK_VERSION,
                    RUNTIME_PROTOCOL_VERSION,
                    &context,
                )
                .and_then(|()| match presented_reason {
                    Some(reason) => Err(reason),
                    None => Ok(()),
                }),
        };
        let verification_context = json!({
            "simulation_rules_version": context.simulation_rules_version.id(),
            "tick_dt_secs": context.tick_dt.as_secs_f32(),
            "runner_tick_dt_secs": runner.tick_dt().as_secs_f32(),
            "tick_dt_matches_runner": context.tick_dt == runner.tick_dt(),
        });
        let inputs_counter = json!({
            "receipt_ticks_executed": candidate.ticks_executed,
            "receipt_inputs_applied": candidate.metrics.inputs_applied,
            "history_inputs": runner.inputs().len(),
        });
        match verdict {
            Ok(()) => Ok(json!({
                "session_id": id,
                "valid": true,
                "stale": false,
                "run_id": candidate.run_id,
                "declared_outcome": declared_value,
                "derived_validation": Self::derived_validation(runner, true),
                "verification_context": verification_context,
                "inputs_counter": inputs_counter,
            })),
            Err(reason) => Ok(json!({
                "session_id": id,
                "valid": false,
                "stale": true,
                "reason": reason,
                "run_id": candidate.run_id,
                "declared_outcome": declared_value,
                "derived_validation": Self::derived_validation(runner, false),
                "verification_context": verification_context,
                "inputs_counter": inputs_counter,
            })),
        }
    }

    /// TASK-628 (AF-03): validated data batch of ordinary
    /// session operations, executed in Rust in one host call —
    /// no caller code runs here (isolated code execution stays
    /// the Code Mode sandbox lane, never this path). Every op
    /// is validated BEFORE anything executes (known method,
    /// object params, same session, no nested guards); the
    /// loop then stops at the first op error (prior ops stay
    /// confirmed in `results`), when the shared cancel flag
    /// rises, or when the cumulative tick budget is crossed.
    /// TASK-686: the result separates budget consumed
    /// (`budget_consumed` vs `budget_limit`, and `budget_exceeded`
    /// when consumption alone crossed the limit — including on
    /// the last operation) from the stop reason (`stop_reason` /
    /// `stopped_due_to_budget`); the soft per-operation limit is
    /// conserved, so a crossing operation executes whole.
    /// `runtime.run` is deliberately not batchable (its own
    /// cancellable call owns the flag lifecycle); `launch` /
    /// `close` / `export` are session-lifecycle ops, not batch
    /// data. The result carries the batch receipt (via
    /// `confirm`) plus per-op records and the call cost.
    fn runtime_batch(&mut self, params: &Map<String, Value>) -> Result<Value, Value> {
        const BATCHABLE: [&str; 8] = [
            "runtime.inspect",
            "runtime.step",
            "runtime.input",
            "runtime.pause",
            "runtime.step_once",
            "runtime.tape",
            "runtime.events",
            "runtime.cancel",
        ];
        let id = arg_string(params, "session_id")?;
        let raw_ops = params.get("ops").and_then(Value::as_array).ok_or_else(|| {
            err(
                "invalid_input",
                "argument `ops` must be an array of {method, params} objects".to_string(),
            )
        })?;
        if raw_ops.is_empty() || raw_ops.len() > MAX_BATCH_OPS {
            return Err(err(
                "invalid_input",
                format!(
                    "argument `ops` must hold 1..={MAX_BATCH_OPS} operations, got {}",
                    raw_ops.len()
                ),
            ));
        }
        // Validate the whole batch before executing anything.
        let mut ops: Vec<(String, Map<String, Value>)> = Vec::with_capacity(raw_ops.len());
        for (index, raw) in raw_ops.iter().enumerate() {
            let object = raw.as_object().ok_or_else(|| {
                err(
                    "invalid_input",
                    format!("batch op {index} must be an object"),
                )
            })?;
            let method = object
                .get("method")
                .and_then(Value::as_str)
                .ok_or_else(|| {
                    err(
                        "invalid_input",
                        format!("batch op {index} must name a `method`"),
                    )
                })?
                .to_string();
            if !BATCHABLE.contains(&method.as_str()) {
                return Err(err(
                    "invalid_input",
                    format!(
                        "batch op {index}: method `{method}` is not batchable \
                             (allowed: {})",
                        BATCHABLE.join(", ")
                    ),
                ));
            }
            let mut sub = match object.get("params") {
                None | Some(Value::Null) => Map::new(),
                Some(Value::Object(map)) => map.clone(),
                Some(_) => {
                    return Err(err(
                        "invalid_input",
                        format!("batch op {index} `params` must be an object"),
                    ));
                }
            };
            for guard_key in ["expected_revision", "idempotency_key"] {
                if sub.contains_key(guard_key) {
                    return Err(err(
                        "invalid_input",
                        format!(
                            "batch op {index}: `{guard_key}` belongs to the batch \
                                 call, not to sub-operations"
                        ),
                    ));
                }
            }
            match sub.get("session_id") {
                None | Some(Value::Null) => {}
                Some(Value::String(other)) if other == &id => {}
                Some(_) => {
                    return Err(err(
                        "invalid_input",
                        format!(
                            "batch op {index} names a different session; a batch \
                                 runs on its own `session_id`"
                        ),
                    ));
                }
            }
            sub.insert("session_id".to_string(), json!(id));
            ops.push((method, sub));
        }
        // Batch-level guard (idempotency replay wins, then the
        // revision check), exactly like every mutating method.
        {
            let session = self.session_mut(params)?;
            if let Some(replay) = Self::check_guard(session, params, "runtime.batch")? {
                return Ok(replay);
            }
            // Fresh batch = fresh intent (mirrors runtime.run):
            // a cancel raised before this call does not poison
            // it; one raised during execution stops the loop.
            session.cancelled.store(false, Ordering::SeqCst);
        }
        let tick_of = |service: &Self| -> u64 {
            service
                .sessions
                .get(&id)
                .map(|s| s.runner.tick_count())
                .unwrap_or(0)
        };
        let mut results: Vec<Value> = Vec::with_capacity(ops.len());
        let mut executed: u64 = 0;
        let mut ticks_spent: u64 = 0;
        let mut cancelled = false;
        // TASK-686: consumed budget and stop reason are kept
        // apart. `budget_exceeded` (derived after the loop) only
        // reports consumption over `MAX_BATCH_TICKS`;
        // `stop_reason` / `stopped_due_to_budget` report why the
        // loop actually stopped. Crossing the limit on the last
        // operation therefore no longer leaves `budget_exceeded`
        // false — there was simply nothing left to stop.
        let mut stopped_due_to_budget = false;
        let mut stop_reason: Option<&'static str> = None;
        let mut stopped_error: Option<Value> = None;
        for (index, (method, sub)) in ops.iter().enumerate() {
            let flag = self.sessions.get(&id).map(|s| Arc::clone(&s.cancelled));
            if flag.is_some_and(|f| f.load(Ordering::SeqCst)) {
                cancelled = true;
                stop_reason = Some("cancelled");
                break;
            }
            let before = tick_of(self);
            match self.dispatch_inner(method, sub) {
                Ok(result) => {
                    let spent = tick_of(self).saturating_sub(before);
                    ticks_spent += spent;
                    executed += 1;
                    results.push(json!({
                        "method": method, "ok": true, "result": result,
                        "ticks_executed": spent,
                    }));
                    // Soft limit per operation (documented on
                    // `MAX_BATCH_TICKS`): the crossing operation
                    // already completed whole above; the loop
                    // stops here only when operations remain.
                    // Crossing on the last operation sets no stop
                    // reason — the batch completed — while the
                    // derived `budget_exceeded` still reports the
                    // consumption.
                    if ticks_spent > MAX_BATCH_TICKS && index + 1 < ops.len() {
                        stopped_due_to_budget = true;
                        stop_reason = Some("budget_exceeded");
                        break;
                    }
                }
                Err(error) => {
                    if executed == 0 {
                        return Err(error);
                    }
                    results.push(json!({
                        "method": method, "ok": false, "error": error.clone(),
                    }));
                    stop_reason = Some("error");
                    stopped_error = Some(error);
                    break;
                }
            }
        }
        // Pure consumption (TASK-686): over the limit even when
        // no posterior operation remained to be stopped.
        let budget_exceeded = ticks_spent > MAX_BATCH_TICKS;
        let result = json!({
            "session_id": id,
            "ops_requested": ops.len(),
            "ops_executed": executed,
            "results": results,
            "cancelled": cancelled,
            "budget_exceeded": budget_exceeded,
            "budget_consumed": ticks_spent,
            "budget_limit": MAX_BATCH_TICKS,
            "stop_reason": stop_reason.unwrap_or("completed"),
            "stopped_due_to_budget": stopped_due_to_budget,
            "error": stopped_error,
            "cost": {
                "calls": executed,
                "ticks_executed": ticks_spent,
            },
        });
        let session = self.session_mut(params)?;
        Self::confirm(session, params, "runtime.batch", result)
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
        crate::schema::__test_only::register_builtins();
        let schemas = crate::schema::combined_registry();
        let bevy_doc: crate::SceneDocument = serde_json::from_value(
            serde_json::to_value(&doc).expect("model scene always serializes"),
        )
        .map_err(|e| err("invalid_input", format!("scene is not exportable: {e}")))?;
        let result = crate::export_rust_source(&bevy_doc, &schemas);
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
            Some(doc) => verify_replay_document_text(&replay, doc, radius, &BevyDocumentPlayback),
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
    fn playtest_propose_correction(&mut self, params: &Map<String, Value>) -> Result<Value, Value> {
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

    /// TASK-628: public dispatch counts the call cost of every
    /// successful `runtime.*` dispatch against its session
    /// (calls + ticks actually executed), saved on the session
    /// and reported by `runtime.inspect` (`call_cost`). Batch
    /// sub-operations run through `dispatch_inner` and are
    /// priced by the batch result itself, counted once here.
    /// TASK-653: these transport metrics live in the dispatcher,
    /// not in the handlers, so the read-only `runtime.inspect`
    /// (`&self`) is still accounted without taking mutable
    /// session access; a failed dispatch (e.g. `not_found` for
    /// an unknown session) counts nothing and creates nothing.
    ///
    /// # Example: reading evidence (TASK-645)
    ///
    /// `valid` attests only that the presented receipt is
    /// still bound to this session; a demonstrated victory
    /// additionally needs
    /// `derived_validation.status == "accredited"`. The
    /// first session declares `"passed"` after one ordinary
    /// tick: the receipt still verifies (`valid: true`)
    /// while the victory assertion stays unsatisfied and
    /// the derived validation stays `unverified`. The
    /// second observes a real win and is accredited.
    ///
    /// ```rust
    /// use editor_bevy::runtime_service::RuntimeService;
    /// use serde_json::json;
    ///
    /// let stamp = std::time::SystemTime::now()
    ///     .duration_since(std::time::UNIX_EPOCH)
    ///     .map(|d| d.as_nanos())
    ///     .unwrap_or(0);
    /// let root = std::env::temp_dir().join(format!(
    ///     "bevy2d-doc669-evidence-{}-{stamp}",
    ///     std::process::id()
    /// ));
    /// let entity = |id: &str, name: &str, extra: serde_json::Value| {
    ///     json!({
    ///         "id": id, "name": name, "components": [
    ///             {"type_id": "editor.Name",
    ///              "values": {"name": name}},
    ///             {"type_id": "editor.Transform2D", "values": {
    ///                 "translation": {"x": 0.0, "y": 0.0},
    ///                 "rotation": 0.0,
    ///                 "scale": {"x": 1.0, "y": 1.0}}},
    ///             extra,
    ///         ]
    ///     })
    /// };
    /// let controller = json!({
    ///     "type_id": "game.PlayerController",
    ///     "values": {"speed": 200.0, "jump_force": 400.0}
    /// });
    /// let write_scene = |dir: &std::path::Path, doc: serde_json::Value| {
    ///     let scenes = dir.join("scenes");
    ///     std::fs::create_dir_all(&scenes).unwrap();
    ///     std::fs::write(
    ///         scenes.join("a.scene.json"),
    ///         format!("{doc}\n"),
    ///     )
    ///     .unwrap();
    /// };
    /// let params = |value: serde_json::Value| {
    ///     value.as_object().expect("params object").clone()
    /// };
    /// // Linked execution, failed victory assertion: one
    /// // ordinary tick on an unwinnable scene.
    /// let plain_dir = root.join("plain");
    /// write_scene(
    ///     &plain_dir,
    ///     json!({
    ///         "version": "0.1", "scene_id": "doc669plain",
    ///         "name": "Doc669Plain",
    ///         "entities": [entity("player", "Player", controller.clone())]
    ///     }),
    /// );
    /// let mut plain = RuntimeService::new(Some(plain_dir.clone()));
    /// let plain_session = plain
    ///     .dispatch_method(
    ///         "runtime.launch",
    ///         &params(json!({ "path": "scenes/a.scene.json" })),
    ///     )
    ///     .expect("launch plain")["session_id"]
    ///     .as_str()
    ///     .expect("plain session id")
    ///     .to_string();
    /// plain
    ///     .dispatch_method(
    ///         "runtime.step",
    ///         &params(json!({
    ///             "session_id": plain_session, "ticks": 1,
    ///             "input": {"right": true}
    ///         })),
    ///     )
    ///     .expect("plain step");
    /// let receipt = plain
    ///     .dispatch_method(
    ///         "runtime.receipt",
    ///         &params(json!({
    ///             "session_id": plain_session,
    ///             "outcome": "passed"
    ///         })),
    ///     )
    ///     .expect("plain receipt");
    /// assert_eq!(receipt["declared_outcome"], json!("passed"));
    /// assert_eq!(
    ///     receipt["derived_validation"]["status"],
    ///     json!("unverified")
    /// );
    /// let victory = receipt["derived_validation"]["assertions"]
    ///     .as_array()
    ///     .expect("assertions")
    ///     .iter()
    ///     .find(|a| a["name"] == json!("observed_victory"))
    ///     .expect("victory assertion");
    /// assert_eq!(victory["satisfied"], json!(false));
    /// let verdict = plain
    ///     .dispatch_method(
    ///         "runtime.verify_receipt",
    ///         &params(json!({
    ///             "session_id": plain_session,
    ///             "receipt": receipt
    ///         })),
    ///     )
    ///     .expect("verify plain");
    /// // Bound to the session (`valid`), yet no demonstrated
    /// // victory: linkage is not accreditation.
    /// assert_eq!(verdict["valid"], json!(true));
    /// assert_eq!(verdict["declared_outcome"], json!("passed"));
    /// assert_eq!(
    ///     verdict["derived_validation"]["status"],
    ///     json!("unverified")
    /// );
    /// // Verified victory: Player, Pickup and Goal share the
    /// // origin, so one idle tick reaches the goal.
    /// let win_dir = root.join("win");
    /// write_scene(
    ///     &win_dir,
    ///     json!({
    ///         "version": "0.1", "scene_id": "doc669win",
    ///         "name": "Doc669Win",
    ///         "entities": [
    ///             entity("player", "Player", controller),
    ///             entity(
    ///                 "pickup", "Pickup",
    ///                 json!({"type_id": "editor.Name",
    ///                        "values": {"name": "Pickup"}}),
    ///             ),
    ///             entity(
    ///                 "goal", "Goal",
    ///                 json!({"type_id": "editor.Name",
    ///                        "values": {"name": "Goal"}}),
    ///             ),
    ///         ]
    ///     }),
    /// );
    /// let mut win = RuntimeService::new(Some(win_dir.clone()));
    /// let win_session = win
    ///     .dispatch_method(
    ///         "runtime.launch",
    ///         &params(json!({ "path": "scenes/a.scene.json" })),
    ///     )
    ///     .expect("launch win")["session_id"]
    ///     .as_str()
    ///     .expect("win session id")
    ///     .to_string();
    /// win.dispatch_method(
    ///     "runtime.step",
    ///     &params(json!({
    ///         "session_id": win_session, "ticks": 1
    ///     })),
    /// )
    /// .expect("winning step");
    /// let receipt = win
    ///     .dispatch_method(
    ///         "runtime.receipt",
    ///         &params(json!({
    ///             "session_id": win_session,
    ///             "outcome": "passed"
    ///         })),
    ///     )
    ///     .expect("win receipt");
    /// assert_eq!(
    ///     receipt["derived_validation"]["status"],
    ///     json!("accredited")
    /// );
    /// assert_eq!(
    ///     receipt["derived_validation"]["observed_outcome"],
    ///     json!("win")
    /// );
    /// let verdict = win
    ///     .dispatch_method(
    ///         "runtime.verify_receipt",
    ///         &params(json!({
    ///             "session_id": win_session,
    ///             "receipt": receipt
    ///         })),
    ///     )
    ///     .expect("verify win");
    /// assert_eq!(verdict["valid"], json!(true));
    /// assert_eq!(
    ///     verdict["derived_validation"]["status"],
    ///     json!("accredited")
    /// );
    /// std::fs::remove_dir_all(&root).unwrap();
    /// ```
    pub fn dispatch_method(
        &mut self,
        method: &str,
        params: &Map<String, Value>,
    ) -> Result<Value, Value> {
        let session_id = arg_opt_string(params, "session_id");
        let ticks_before = session_id
            .as_deref()
            .and_then(|id| self.sessions.get(id))
            .map(|s| s.runner.tick_count());
        let result = self.dispatch_inner(method, params);
        if result.is_ok() && method.starts_with("runtime.") {
            if let (Some(id), Some(before)) = (&session_id, ticks_before) {
                if let Some(session) = self.sessions.get_mut(id) {
                    let now = session.runner.tick_count();
                    session.confirmed_calls += 1;
                    session.ticks_executed_total += now.saturating_sub(before);
                }
            }
        }
        result
    }

    fn dispatch_inner(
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
            "runtime.pause" => self.runtime_pause(params),
            "runtime.step_once" => self.runtime_step_once(params),
            "runtime.tape" => self.runtime_tape(params),
            "runtime.events" => self.runtime_events(params),
            "runtime.batch" => self.runtime_batch(params),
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
