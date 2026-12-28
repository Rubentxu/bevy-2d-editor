//! Playground workspace WASM bridge (TASK-269).
//!
//! Thin graphic-session exports over the shared composition
//! cores: [`GraphicPlaygroundSession`] (editor-application)
//! runs the native playground flow
//! (discover → experiment → publish → preview →
//! apply/reject → annotate → playtest → snapshot) against
//! the document the GUI has open, instead of a stored scene.
//! This module owns only the session holder and the GUI-book
//! mirroring (staged proposals drain into the `EditorSession`
//! pending map the ChangeWorkbench reads; consumed ids drain
//! out of it) — no flow logic lives here, and none in React:
//! the panel composes flow JSON and renders reports.
//!
//! The snapshot merges the executor book with the GUI pending
//! map (union by id): proposals staged by the flow are
//! inserted into the GUI book at drain time, so both views
//! agree; a proposal approved from the ChangeWorkbench
//! instead of the flow apply step leaves the executor book
//! entry visible in the merged snapshot rather than hiding
//! the divergence. The flow apply/reject steps remain the
//! atomic lane for flow-staged proposals.

use wasm_bindgen::JsValue;
use wasm_bindgen::prelude::wasm_bindgen;

use editor_application::playground_graphic::GraphicPlaygroundFlow;
use editor_application::playtest::{
    PlaytestError, contrast_replay_text, default_window_radius, diagnose_divergence,
    diagnose_divergence_for_entity, inspect_replay_text, parse_replay_text, verify_replay,
    verify_replay_text,
};
use editor_model::error_code::ErrorCode;
use editor_model::ids::StableId;

/// Scene label carried in graphic reports (there is no
/// stored path on this lane).
const GRAPHIC_SCENE_LABEL: &str = "graphic-session";

fn lock_playground<T>(
    result: Result<T, std::sync::PoisonError<T>>,
) -> Result<T, JsValue> {
    result.map_err(|e| JsValue::from_str(&format!("Playground session lock poisoned: {}", e)))
}

/// Workspace diagnosis over the open document: executor
/// snapshot with the GUI pending book merged in (see module
/// docs). Returns the graphic snapshot object (same shape as
/// the native `playground.snapshot` payload, with a
/// live-document `scene` summary instead of stored-path info).
#[wasm_bindgen]
pub fn playground_snapshot_graphic() -> Result<JsValue, JsValue> {
    let container = crate::playground_container()
        .ok_or_else(|| JsValue::from_str("EditorSession not initialized"))?;
    let doc = crate::with_session(|s| s.focused_scene().and_then(|f| f.doc().cloned()))
        .flatten()
        .ok_or_else(|| JsValue::from_str("No active scene"))?;
    let mut snapshot = {
        let guard = lock_playground(container.lock())?;
        guard.snapshot_at(&doc)
    };
    // Union with the GUI pending book (ChangeWorkbench
    // truth): executor entries keep their order; GUI-only
    // summaries append. A flow-staged proposal lives in both
    // books under one id and is listed once.
    for summary in crate::gui_pending_summaries()? {
        if !snapshot
            .pending_changes
            .iter()
            .any(|cs| cs.id == summary.id)
        {
            snapshot.pending_changes.push(summary);
        }
    }
    use serde::Serialize as _;
    snapshot
        .serialize(&serde_wasm_bindgen::Serializer::new().serialize_maps_as_objects(true))
        .map_err(|e| JsValue::from_str(&format!("Serialization error: {}", e)))
}

/// Execute one graphic playground flow against the open
/// document. `flow_json` is the native `PlaygroundFlow` JSON
/// shape (`{flow_id, steps}`); returns the report JSON
/// string (native `PlaygroundReport` shape). Step failures
/// are reported in the report, never thrown; only malformed
/// flow JSON, a missing active scene, or a pre-step shape
/// failure (empty id / zero steps) throws — as the shared
/// `{code, message}` error object JSON.
#[wasm_bindgen]
pub fn playground_run_graphic(flow_json: &str) -> Result<String, JsValue> {
    let flow: GraphicPlaygroundFlow = serde_json::from_str(flow_json).map_err(|e| {
        JsValue::from_str(
            &serde_json::json!({
                "code": ErrorCode::InvalidFlow,
                "message": format!("Invalid playground flow JSON: {}", e),
            })
            .to_string(),
        )
    })?;
    let container = crate::playground_container()
        .ok_or_else(|| JsValue::from_str("EditorSession not initialized"))?;
    // GUI→graphic import: proposals pending in the
    // ChangeWorkbench book that the graphic book does not
    // hold yet are proposed into it (guard/CAS validated by
    // the shared core; legacy guard-less proposals that fail
    // validation stay GUI-only and remain visible via the
    // snapshot merge). This is what lets a flow preview /
    // apply / reject a workbench-staged proposal — one
    // pending truth, both surfaces (TASK-269).
    let gui_pending = crate::gui_pending_change_sets_full()?;
    let report = {
        let mut guard = lock_playground(container.lock())?;
        crate::with_session_mut(|s| {
            let doc = s
                .focused_scene_mut()
                .and_then(|f| f.doc_mut())
                .ok_or_else(|| "No active scene".to_string())?;
            for cs in &gui_pending {
                if guard.change_sets().inspect(&cs.id).is_none() {
                    let _ = guard.change_sets().propose(doc, None, cs);
                }
            }
            guard
                .run_flow(
                    doc,
                    GRAPHIC_SCENE_LABEL,
                    &flow,
                    &editor_bevy::operation_log::ProcessorApply,
                )
                .map_err(|e| e.error_object().to_string())
        })
        .ok_or_else(|| JsValue::from_str("EditorSession not initialized"))?
        .map_err(|e| JsValue::from_str(&e))?
    };
    // Mirror staged/consumed into the GUI pending book AFTER
    // the session-port closure has returned (no nested
    // session locks): staged proposals become visible in the
    // ChangeWorkbench; applied/rejected ids leave it.
    let (staged, consumed) = {
        let mut guard = lock_playground(container.lock())?;
        (guard.take_staged(), guard.take_consumed())
    };
    for cs in staged {
        crate::insert_gui_pending(cs)?;
    }
    for change_id in &consumed {
        crate::remove_gui_pending(change_id)?;
    }
    serde_json::to_string(&report)
        .map_err(|e| JsValue::from_str(&format!("Serialization error: {}", e)))
}

/// List the installed generators (TASK-368): `GeneratorSummary`
/// objects over the graphic session's hydrated registry (the
/// same registry experiment steps use — one registry, lazily
/// hydrated on first use). Read-only discovery for the GUI
/// picker; generator *execution* stays on the native lane
/// (`graphic-experiment` NOT_RUN entry in the snapshot).
/// Throws only on an uninitialized session or a poisoned lock.
#[wasm_bindgen]
pub fn playground_generators_list() -> Result<JsValue, JsValue> {
    let container = crate::playground_container()
        .ok_or_else(|| JsValue::from_str("EditorSession not initialized"))?;
    let summaries = {
        let mut guard = lock_playground(container.lock())?;
        guard
            .list_generators()
            .map_err(|e| JsValue::from_str(&e.error_object().to_string()))?
    };
    use serde::Serialize as _;
    summaries
        .serialize(&serde_wasm_bindgen::Serializer::new().serialize_maps_as_objects(true))
        .map_err(|e| JsValue::from_str(&format!("Serialization error: {}", e)))
}

/// Describe one installed generator (TASK-368): the
/// `GeneratorDescription` object — summary plus grants and
/// the verbatim `parameters_schema` (JSON Schema) a picker
/// builds its parameter form from. Absent ids throw the
/// shared `{code, message}` error object JSON with code
/// `generator_not_found`, mirroring `playground_run_graphic`
/// pre-step failures.
#[wasm_bindgen]
pub fn playground_generators_describe(generator_id: &str) -> Result<JsValue, JsValue> {
    let container = crate::playground_container()
        .ok_or_else(|| JsValue::from_str("EditorSession not initialized"))?;
    let description = {
        let mut guard = lock_playground(container.lock())?;
        guard
            .describe_generator(generator_id)
            .map_err(|e| JsValue::from_str(&e.error_object().to_string()))?
    };
    use serde::Serialize as _;
    description
        .serialize(&serde_wasm_bindgen::Serializer::new().serialize_maps_as_objects(true))
        .map_err(|e| JsValue::from_str(&format!("Serialization error: {}", e)))
}

// ─── Replay bridge (TASK-369) ─────────────────────────────────────
//
// The shared playtest core (`editor_application::playtest` over
// `gameplay_runtime`) compiled for wasm32 since this task: verify
// runs the reference Lab world on Bevy's manual update stack in
// the browser, inspect is recorded-side only, and diagnose runs
// the causal three-layer diagnosis against the open document.
// Identity in the diagnosis is by document `StableId` — the
// runtime `FirstDifference` names are display-only and never
// promoted to identity here. Errors throw the shared
// `{code, message}` error object JSON (same pre-step failure
// shape as `playground_run_graphic`). Document-backed playback
// (user worlds via the `DocumentPlayback` port) stays native;
// verification here is against the reference Lab world, exactly
// like the CLI/SDK/MCP default lane.

fn playtest_throw(error: &PlaytestError) -> JsValue {
    JsValue::from_str(&error.error_object().to_string())
}

fn value_to_js(value: &serde_json::Value) -> Result<JsValue, JsValue> {
    use serde::Serialize as _;
    value
        .serialize(&serde_wasm_bindgen::Serializer::new().serialize_maps_as_objects(true))
        .map_err(|e| JsValue::from_str(&format!("Serialization error: {}", e)))
}

/// Verify a replay against the reference Lab world: the shared
/// `verify_replay_text` envelope (`outcome`, verdict or
/// divergence `report`, `first_divergent_tick`, render window,
/// determinism declaration).
#[wasm_bindgen]
pub fn playground_playtest_verify(
    replay_json: &str,
    window_radius: Option<u64>,
) -> Result<JsValue, JsValue> {
    let envelope = verify_replay_text(
        replay_json,
        window_radius.unwrap_or_else(default_window_radius),
    )
    .map_err(|e| playtest_throw(&e))?;
    value_to_js(&envelope)
}

/// Contrast a replay (TASK-634): the same envelope the Rust
/// API returns, including package-layer incompatibilities
/// (`outcome: "incompatible"`, package `contrast` at tick 0,
/// bounded `temporal_window`) that verify throws on. The
/// Game Inspector opens this window; no session transfers.
#[wasm_bindgen]
pub fn playground_playtest_contrast(
    replay_json: &str,
    window_radius: Option<u64>,
) -> Result<JsValue, JsValue> {
    let envelope = contrast_replay_text(
        replay_json,
        window_radius.unwrap_or_else(default_window_radius),
    )
    .map_err(|e| playtest_throw(&e))?;
    value_to_js(&envelope)
}

/// Recorded-side inspection of a replay (no playback): header,
/// the recorded tick at `center_tick` (default: last), shot/event
/// counts, digest, snapshot and render-window plan.
#[wasm_bindgen]
pub fn playground_playtest_inspect(
    replay_json: &str,
    center_tick: Option<u64>,
    radius: Option<u64>,
) -> Result<JsValue, JsValue> {
    let envelope = inspect_replay_text(
        replay_json,
        center_tick,
        radius.unwrap_or_else(default_window_radius),
    )
    .map_err(|e| playtest_throw(&e))?;
    value_to_js(&envelope)
}

/// Verify a replay and, on divergence, diagnose it causally
/// against the open document: `{outcome, report, diagnosis}`
/// where `diagnosis` is `CausalDiagnosis::to_value()`
/// (observation resolved by `StableId`, ranked hypotheses,
/// correction proposal or typed refusal). `entity_id`, when
/// given, targets the divergent entity explicitly (duplicate
/// names). Nothing is staged or applied here — staging a
/// supported correction stays the playground flow's playtest
/// step / ChangeWorkbench lane. A verified replay returns
/// `diagnosis: null`.
#[wasm_bindgen]
pub fn playground_playtest_diagnose(
    replay_json: &str,
    entity_id: Option<String>,
) -> Result<JsValue, JsValue> {
    let doc = crate::with_session(|s| s.focused_scene().and_then(|f| f.doc().cloned()))
        .flatten()
        .ok_or_else(|| JsValue::from_str("No active scene"))?;
    let replay = parse_replay_text(replay_json).map_err(|e| playtest_throw(&e))?;
    let radius = default_window_radius();
    let outcome = verify_replay(&replay, radius).map_err(|e| playtest_throw(&e))?;
    let envelope = match outcome {
        gameplay_runtime::InspectionOutcome::Verified(verdict) => serde_json::json!({
            "ok": true,
            "outcome": "verified",
            "ticks_verified": verdict.ticks_verified,
            "final_digest": verdict.final_digest,
            "diagnosis": serde_json::Value::Null,
        }),
        gameplay_runtime::InspectionOutcome::Diverged(report) => {
            let now_ms = js_sys::Date::now() as u64;
            let diagnosis = match &entity_id {
                Some(id) => {
                    let hint = StableId::new(id.as_str());
                    diagnose_divergence_for_entity(&doc, &report, &hint, now_ms)
                }
                None => diagnose_divergence(&doc, &report, now_ms),
            }
            .map_err(|e| playtest_throw(&e))?;
            serde_json::json!({
                "ok": true,
                "outcome": "diverged",
                "first_divergent_tick": report.tick,
                "detail": report.detail,
                "report": serde_json::to_value(&report).expect("report always serializes"),
                "render_window": serde_json::to_value(gameplay_runtime::render_window(
                    &replay,
                    report.tick,
                    radius,
                ))
                .expect("render window always serializes"),
                "diagnosis": diagnosis.to_value(),
            })
        }
    };
    value_to_js(&envelope)
}
