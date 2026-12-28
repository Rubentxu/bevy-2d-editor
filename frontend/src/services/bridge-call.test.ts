/**
 * Headless node proof for the typed bridge call and the consolidated
 * Gateway decoding (TASK-427, DT-R6-08/09/10). Compiled and run by the
 * shared TASK-403 Node runner (`node tools/pipeline-inventory/
 * node-proofs.mjs --profile quick`), which also compiles this file
 * under `tsc` via the frontend project (`@ts-expect-error` proofs
 * below fail the build if the inferred types stop rejecting).
 *
 * What is real: `callBridge`/`callBridgeSync` inference over
 * `WindowWithBridge`, and `createEditorGateway` decoding over fake
 * bridges — the same code paths the GUI uses. What is simulated: the
 * bridge exports themselves (in-memory fakes with Rust-like wire
 * shapes: JSON strings, plain-text ids, JsValue objects, null).
 *
 * Runtime contract asserted here:
 * - JSON-lane results that are empty, invalid JSON, or of an
 *   incompatible shape produce an explicit `{ok: false}` error —
 *   never a raw string/`null`/empty object passed off as the value.
 * - Text-lane ids and JsValue objects keep their exact contract.
 * - The scene snapshot is the one declared exception: `""`/null
 *   mean "no document open" and decode to a `null` value, which is
 *   what the WebMCP adapter's `not_found` path keys on.
 * - `dispatchCommand` keeps its established error surface
 *   (`{error: "non-JSON dispatch result: ..."}`).
 */

import { callBridge, callBridgeSync, hasBridgeExport } from "./bridge-call";
import {
  __resetEditorGatewayForTests,
  BridgeExportUnavailableError,
  createEditorGateway,
  EXPORT_NOT_AVAILABLE_CODE,
  getBridgeFnTyped,
  isBridgeExportUnavailableError,
  isExportUnavailableError,
  type WindowWithBridge,
} from "./EditorGateway";
import {
  abandonLogicActivation,
  beginLogicActivation,
  beginLogicRead,
  detectModuleCapability,
  detectLogicCapability,
  DiscardExportUnavailableError,
  getEngineBridgeExportNames,
  hasEngineBridgeExport,
  registerBridgeBinding,
  getEngineBridge,
  getLogicConnectionEpoch,
  getLogicReadHealth,
  getLogicReadObservation,
  getPendingLogicActivation,
  isCurrentLogicActivation,
  isCurrentLogicRead,
  joinLogicRead,
  logicReadHealthEntry,
  LOGIC_EXPORT_NAMES,
  LOGIC_READ_EXPORTS,
  noteLogicCapability,
  noteLogicReadOutcome,
  publishLogicActivation,
  publishLogicRead,
  subscribeLogicReadHealth,
  subscribeLogicReadObservation,
} from "../engine-bridge";

// ── tiny assertion helpers (same pattern as webmcp-adapter.test.ts) ───────

let assertions = 0;

function check(condition: boolean, label: string): void {
  assertions += 1;
  if (!condition) throw new Error(`assertion failed: ${label}`);
  console.log(`ok ${assertions} - ${label}`);
}

function eq(actual: unknown, expected: unknown, label: string): void {
  assertions += 1;
  const a = JSON.stringify(actual);
  const e = JSON.stringify(expected);
  if (a !== e) {
    throw new Error(`assertion failed: ${label} (got ${a}, want ${e})`);
  }
  console.log(`ok ${assertions} - ${label}`);
}

// ── compile-time proofs (never invoked; `tsc` checks the body) ───────────
// Every `@ts-expect-error` must suppress a real error: if inference ever
// regresses to `unknown` arguments/returns, `tsc` fails on the unused
// directive. Kept in an uncalled export so the Node runner never executes
// the deliberately ill-typed calls.

export async function bridgeCallCompileProofs(): Promise<void> {
  const schemaText: string = await callBridge("load_schema", "editor.X");
  void schemaText;
  // @ts-expect-error load_schema takes a string typeId, not a number
  await callBridge("load_schema", 123);
  // @ts-expect-error load_schema takes exactly one argument
  await callBridge("load_schema");
  // @ts-expect-error paint_tile coordinates are numbers, not strings
  await callBridge("paint_tile", "asset", "layer", "x", 0, "tileset", 0);
  // @ts-expect-error load_schema returns a string, not a number
  const count: number = await callBridge("load_schema", "editor.X");
  void count;
  const builtin: boolean = callBridgeSync("is_builtin_type", "editor.X");
  void builtin;
  // @ts-expect-error is_builtin_type returns boolean, not string
  const builtinText: string = callBridgeSync("is_builtin_type", "editor.X");
  void builtinText;
  // @ts-expect-error __bevyEngineStarted is a boolean flag, not a binding
  await callBridge("__bevyEngineStarted");
  // TASK-710: the typed free-function resolver carries the binding's
  // own signature (string in, string/Promise<string> out).
  const typedLoadSchema = getBridgeFnTyped("load_schema");
  if (typedLoadSchema) {
    const schemaPromise: string | Promise<string> = typedLoadSchema("editor.X");
    void schemaPromise;
    // @ts-expect-error typed resolver: load_schema takes a string, not a number
    typedLoadSchema(123);
  }
}

// ── gateway decoding proofs ────────────────────────────────────────────────

async function proofGatewayDecoding(): Promise<void> {
  // Playground run lane (JSON string + report shape guard).
  const badRun = createEditorGateway({
    playground_run_graphic: () => "not-json",
  });
  const badRunResult = await badRun.runPlaygroundFlow({ flow_id: "f" });
  check(!badRunResult.ok, "playground run: invalid JSON is an explicit error");
  check(
    !badRunResult.ok && badRunResult.error.includes("invalid JSON"),
    "playground run: error names the invalid JSON cause",
  );

  const shapelessRun = createEditorGateway({
    playground_run_graphic: () => "{}",
  });
  const shapelessResult = await shapelessRun.runPlaygroundFlow({});
  check(
    !shapelessResult.ok,
    "playground run: {} without flow_id is a shape error",
  );
  check(
    !shapelessResult.ok && shapelessResult.error.includes("flow_id"),
    "playground run: shape error names the expected flow_id",
  );

  const goodRun = createEditorGateway({
    playground_run_graphic: (json: string) => {
      const flow = JSON.parse(json) as { flow_id: string };
      return JSON.stringify({ flow_id: flow.flow_id, completed: true });
    },
  });
  const goodRunResult = await goodRun.runPlaygroundFlow({ flow_id: "f1" });
  check(goodRunResult.ok, "playground run: valid JSON report passes");
  eq(
    goodRunResult.ok ? goodRunResult.value.flow_id : null,
    "f1",
    "playground run: flow_id preserved",
  );

  const missingRun = createEditorGateway({});
  const missingRunResult = await missingRun.runPlaygroundFlow({});
  check(!missingRunResult.ok, "playground run: missing export errors");
  eq(
    missingRunResult.ok ? null : missingRunResult.error,
    "playground_run_graphic export not available",
    "playground run: missing-export message preserved",
  );

  // JsValue lane: objects pass through, strings must be valid JSON,
  // and the parsed shape must match the consumer's contract.
  const objectSnapshot = createEditorGateway({
    playground_snapshot_graphic: () => ({
      scene: {},
      pending_changes: [],
    }),
  });
  const objectSnapshotResult = await objectSnapshot.getPlaygroundSnapshot();
  check(
    objectSnapshotResult.ok,
    "playground snapshot: JS object passes through",
  );

  const scalarSnapshot = createEditorGateway({
    playground_snapshot_graphic: () => "42",
  });
  const scalarSnapshotResult = await scalarSnapshot.getPlaygroundSnapshot();
  check(
    !scalarSnapshotResult.ok,
    "playground snapshot: JSON scalar is a shape error, not a value",
  );

  const badGenerators = createEditorGateway({
    playground_generators_list: () => ({ not: "an array" }),
  });
  const badGeneratorsResult = await badGenerators.listPlaygroundGenerators();
  check(
    !badGeneratorsResult.ok,
    "generators list: JS object is a shape error (array expected)",
  );

  const stringGenerators = createEditorGateway({
    playground_generators_list: () => JSON.stringify([{ id: "g1" }]),
  });
  const stringGeneratorsResult =
    await stringGenerators.listPlaygroundGenerators();
  check(
    stringGeneratorsResult.ok && stringGeneratorsResult.value.length === 1,
    "generators list: JSON-string array still parses (legacy fake shape)",
  );

  const badDescribe = createEditorGateway({
    playground_generators_describe: () => "not-json",
  });
  const badDescribeResult = await badDescribe.describePlaygroundGenerator("g1");
  check(
    !badDescribeResult.ok && badDescribeResult.error.includes("invalid JSON"),
    "generator describe: invalid JSON string is an explicit error",
  );

  const badPlaytest = createEditorGateway({
    playground_playtest_verify: () => "not-json",
  });
  const badPlaytestResult = await badPlaytest.verifyPlaygroundReplay("{}");
  check(
    !badPlaytestResult.ok &&
      badPlaytestResult.error.includes("playground_playtest_verify") &&
      badPlaytestResult.error.includes("invalid JSON"),
    "playtest verify: invalid JSON names the export and the cause",
  );

  // TASK-634: the contrast lane carries the same envelope the
  // Rust API returns (package incompatibility at tick 0 with
  // its bounded temporal window) through the gateway verbatim.
  const contrastEnvelope = {
    ok: true,
    outcome: "incompatible",
    contrast: {
      layer: "package",
      kind: "simulation_rules",
      tick: 0,
      entity_name: null,
      field: "header.simulation_rules_version",
      expected: "sim-rules-v1-10hz, sim-rules-v2-60hz",
      actual: "sim-rules-v9-999hz",
    },
    temporal_window: [
      { tick: 0, status: "not_reached" },
      { tick: 1, status: "not_reached" },
    ],
    verification_layers: {
      package: { status: "failed" },
      simulation: { status: "not_run" },
      interactive: { status: "not_run" },
    },
  };
  const contrastGateway = createEditorGateway({
    playground_playtest_contrast: () => JSON.stringify(contrastEnvelope),
  });
  const contrastResult = await contrastGateway.contrastPlaygroundReplay("{}");
  check(
    contrastResult.ok &&
      (contrastResult.value as { outcome?: unknown }).outcome ===
        "incompatible" &&
      (
        contrastResult.value as {
          contrast?: { field?: unknown; tick?: unknown };
        }
      ).contrast?.field === "header.simulation_rules_version" &&
      (
        contrastResult.value as {
          contrast?: { field?: unknown; tick?: unknown };
        }
      ).contrast?.tick === 0,
    "playtest contrast: package envelope passes the gateway verbatim (tick 0, field named)",
  );
  const badContrast = createEditorGateway({
    playground_playtest_contrast: () => "not-json",
  });
  const badContrastResult = await badContrast.contrastPlaygroundReplay("{}");
  check(
    !badContrastResult.ok &&
      badContrastResult.error.includes("playground_playtest_contrast") &&
      badContrastResult.error.includes("invalid JSON"),
    "playtest contrast: invalid JSON names the export and the cause",
  );

  // Scene snapshot lane: the declared empty/null exception.
  const emptySnapshot = createEditorGateway({
    get_scene_snapshot: () => "",
  });
  const emptySnapshotResult = await emptySnapshot.getSceneSnapshot();
  check(
    emptySnapshotResult.ok && emptySnapshotResult.value === null,
    "scene snapshot: empty string decodes to null (no document open)",
  );

  const nullSnapshot = createEditorGateway({
    get_scene_snapshot: () => null as unknown as string,
  });
  const nullSnapshotResult = await nullSnapshot.getSceneSnapshot();
  check(
    nullSnapshotResult.ok && nullSnapshotResult.value === null,
    "scene snapshot: JsValue null decodes to a null value",
  );

  const badSnapshot = createEditorGateway({
    get_scene_snapshot: () => "not-json",
  });
  const badSnapshotResult = await badSnapshot.getSceneSnapshot();
  check(
    !badSnapshotResult.ok,
    "scene snapshot: invalid JSON string is an explicit error",
  );

  const arraySnapshot = createEditorGateway({
    get_scene_snapshot: () => "[]",
  });
  const arraySnapshotResult = await arraySnapshot.getSceneSnapshot();
  check(
    !arraySnapshotResult.ok,
    "scene snapshot: JSON array is a shape error (document object expected)",
  );

  // Propose JSON lane (previously fell back to the raw string value).
  const badPropose = createEditorGateway({
    propose: () => "plain text proposal",
  });
  const badProposeResult = await badPropose.propose({
    prompt: "p",
    scene: "{}",
    schemas: "[]",
  });
  check(
    !badProposeResult.ok && badProposeResult.error.includes("invalid JSON"),
    "propose: non-JSON result is an explicit error, not a raw-string value",
  );

  // approveSelectedOps receipt lane (previously ok:true with raw string).
  const badApprove = createEditorGateway({
    approve_selected_ops: () => "not-json",
  });
  const badApproveResult = await badApprove.approveSelectedOps("cs1", [0]);
  check(
    !badApproveResult.ok,
    "approveSelectedOps: invalid JSON is an explicit error, not ok with raw string",
  );

  const goodApprove = createEditorGateway({
    approve_selected_ops: () =>
      JSON.stringify({
        applied: 1,
        applied_indices: [0],
        failed: null,
        remaining: null,
      }),
  });
  const goodApproveResult = await goodApprove.approveSelectedOps("cs1", [0]);
  check(
    goodApproveResult.ok && goodApproveResult.value.applied === 1,
    "approveSelectedOps: valid receipt JSON passes through",
  );

  // Text lane: plain ChangeSet id preserved exactly.
  const textSubmit = createEditorGateway({
    submit_pending_change_set: () => "cs-42",
  });
  const textSubmitResult = await textSubmit.submitPendingChangeSet({});
  check(
    textSubmitResult.ok && textSubmitResult.value === "cs-42",
    "submitPendingChangeSet: plain-text id contract preserved",
  );

  const objectSubmit = createEditorGateway({
    submit_pending_change_set: () => ({ id: "cs-42" }) as unknown as string,
  });
  const objectSubmitResult = await objectSubmit.submitPendingChangeSet({});
  check(
    !objectSubmitResult.ok,
    "submitPendingChangeSet: non-string result is an explicit error",
  );

  // Dispatch keeps its established DispatchResult error surface.
  const badDispatch = createEditorGateway({
    dispatch_command: () => "not-json",
  });
  const badDispatchResult = await badDispatch.dispatchCommand({});
  eq(
    badDispatchResult.error,
    "non-JSON dispatch result: not-json",
    "dispatchCommand: non-JSON error surface preserved",
  );

  // TASK-508: well-formed JSON with a malformed RESULT shape is a
  // typed error at the gateway frontier, never a success result
  // with invented fields (the audit sonda accredited all three).
  for (const [raw, label] of [
    ["{}", "empty object"],
    ["null", "null"],
    ['"unrelated"', "bare string"],
    [
      '{"snapshot":{},"inverse":{"type":"Noop"}}',
      "snapshot without document shape",
    ],
    [
      '{"snapshot":{"version":"1","scene_id":"A","name":"A","entities":[]},"inverse":{"type":"Noop"},"error":"boom"}',
      "error+snapshot contradictory",
    ],
  ] as const) {
    const gw = createEditorGateway({ dispatch_command: () => raw });
    const r = await gw.dispatchCommand({});
    check(
      r.code === "malformed_dispatch_result" &&
        (r.error ?? "").includes("malformed dispatch result"),
      `dispatchCommand TASK-508 ${label}: typed malformed error`,
    );
    check(
      r.snapshot === undefined && r.inverse === undefined,
      `dispatchCommand TASK-508 ${label}: no success payload invented`,
    );
  }

  // Asset catalog: an incompatible parsed shape is an explicit error,
  // never a silently empty catalog.
  const badCatalog = createEditorGateway({
    get_scene_asset_catalog_json: () => JSON.stringify("hello"),
  });
  const badCatalogResult = await badCatalog.getSceneAssetCatalog();
  check(
    !badCatalogResult.ok,
    "asset catalog: JSON string shape is an explicit error, not empty entries",
  );

  const arrayCatalog = createEditorGateway({
    get_scene_asset_catalog_json: () =>
      JSON.stringify([
        {
          asset_id: "a1",
          logical_path: "x.scene",
          role: "actor",
          current_version: 1,
        },
      ]),
  });
  const arrayCatalogResult = await arrayCatalog.getSceneAssetCatalog();
  check(
    arrayCatalogResult.ok && arrayCatalogResult.value.entries.length === 1,
    "asset catalog: plain-array backend shape still normalizes",
  );

  // Pending/summaries JsValue lane (witness-verified): the real
  // exports return JS arrays, not JSON strings.
  const jsPending = createEditorGateway({
    get_pending_change_sets: () =>
      [
        {
          id: "cs1",
          origin: "Human",
          actor: "user",
          rationale: "r",
          op_count: 1,
          submitted_at_ms: 1,
        },
      ] as unknown,
  });
  const jsPendingResult = await jsPending.getPendingChangeSets();
  check(
    jsPendingResult.ok && jsPendingResult.value.length === 1,
    "pending changesets: JS array passes through (real JsValue lane)",
  );

  const stringSummaries = createEditorGateway({
    get_change_set_summaries: () => JSON.stringify([]),
  });
  const stringSummariesResult = await stringSummaries.getChangeSetSummaries();
  check(
    stringSummariesResult.ok && stringSummariesResult.value.length === 0,
    "change-set summaries: JSON-string array still parses",
  );

  const objectPending = createEditorGateway({
    get_pending_change_sets: () => ({}) as unknown,
  });
  const objectPendingResult = await objectPending.getPendingChangeSets();
  check(
    !objectPendingResult.ok,
    "pending changesets: JS object is a shape error (array expected)",
  );
}

// ── typed callBridge runtime proofs (engine-bridge registry seam) ─────────

async function proofTypedCallBridge(): Promise<void> {
  const registry = getEngineBridge() as Record<string, unknown>;
  registry["load_schema"] = (typeId: string) =>
    JSON.stringify({ type_id: typeId });
  registry["is_builtin_type"] = (typeId: string) =>
    typeId.startsWith("editor.");
  // `readBridge()` returns null without a `window` global (Node), so
  // stub the minimal global the gateway checks before resolving the
  // engine-bridge registry. `callBridge` never awaits readiness.
  const globals = globalThis as unknown as Record<string, unknown>;
  let stubbedWindow = false;
  if (typeof globals["window"] === "undefined") {
    globals["window"] = globals;
    stubbedWindow = true;
  }
  __resetEditorGatewayForTests();
  try {
    const schemaText: string = await callBridge("load_schema", "editor.X");
    eq(
      (JSON.parse(schemaText) as { type_id: string }).type_id,
      "editor.X",
      "callBridge: inferred string return carries the bridge payload",
    );
    const builtin: boolean = callBridgeSync("is_builtin_type", "editor.X");
    check(
      builtin === true,
      "callBridgeSync: is_builtin_type returns a real boolean",
    );
    let missingThrew = false;
    try {
      await callBridge("get_validation_issues_wasm");
    } catch (e) {
      missingThrew = e instanceof Error && e.message.includes("not available");
    }
    check(
      missingThrew,
      "callBridge: missing binding throws (fail-fast contract)",
    );
  } finally {
    delete registry["load_schema"];
    delete registry["is_builtin_type"];
    __resetEditorGatewayForTests();
    if (stubbedWindow) delete globals["window"];
  }
}

// ── TASK-459: logic capability detection + explicit-code precedence ────────

function proofLogicCapabilityAndClassifier(): void {
  const complete: Record<string, unknown> = {};
  for (const name of LOGIC_EXPORT_NAMES) complete[name] = () => undefined;
  const capComplete = detectLogicCapability(complete);
  check(
    capComplete.available && capComplete.missing.length === 0,
    "TASK-459 detect: complete module reports logic available",
  );

  const capEmpty = detectLogicCapability({});
  check(
    !capEmpty.available &&
      capEmpty.missing.length === LOGIC_EXPORT_NAMES.length,
    "TASK-459 detect: empty module reports every logic export missing",
  );

  const capNull = detectLogicCapability(null);
  check(
    !capNull.available && capNull.missing.length === LOGIC_EXPORT_NAMES.length,
    "TASK-459 detect: null module reports logic unavailable",
  );

  const partial: Record<string, unknown> = { ...complete };
  delete partial["redo_logic"];
  const capPartial = detectLogicCapability(partial);
  check(
    !capPartial.available &&
      capPartial.missing.length === 1 &&
      capPartial.missing[0] === "redo_logic",
    `TASK-459 detect: single missing interior export named (got ${JSON.stringify(capPartial.missing)})`,
  );

  // Explicit code wins over legacy text (TASK-459 AC2): a core
  // rejection (`invalid_input`) whose message matches the
  // historical unavailable wording is NOT classified unavailable.
  check(
    !isExportUnavailableError(
      "dispatch_command export not available: core rejected the input",
      "invalid_input",
    ),
    "TASK-459 classifier: explicit invalid_input beats legacy text",
  );
  check(
    !isExportUnavailableError(
      "bridge binding redo_logic unavailable",
      "invalid_input",
    ),
    "TASK-459 classifier: explicit code beats bridge-binding text",
  );
  check(
    !isExportUnavailableError(undefined, "invalid_input"),
    "TASK-459 classifier: explicit non-absence code alone is a rejection",
  );
  check(
    isExportUnavailableError(
      "wasm export not available",
      EXPORT_NOT_AVAILABLE_CODE,
    ),
    "TASK-459 classifier: explicit absence code classifies unavailable",
  );
  check(
    isExportUnavailableError("wasm export not available"),
    "TASK-459 classifier: legacy text fallback without code still unavailable",
  );
  check(
    !isExportUnavailableError("kernel error: boom"),
    "TASK-459 classifier: plain mutation failure stays a failure",
  );
}

// ── TASK-483: per-capability logic read health ─────────────────────────────

function proofLogicReadHealth(): void {
  // Fresh module state: no connection detected yet, so every read
  // capability reports unavailable naming its export (the aggregated
  // cause) — represented per capability, not per hook call.
  const initial = getLogicReadHealth();
  check(
    initial.graph.status === "unavailable" &&
      initial.graph.cause === "get_logic_graph export not available" &&
      initial.logState.status === "unavailable" &&
      initial.logState.cause === "get_logic_log_state export not available" &&
      initial.descriptors.status === "unavailable" &&
      initial.descriptors.cause === "get_node_descriptors export not available",
    `TASK-483 health: pre-connect every read unavailable with named cause (got ${JSON.stringify(initial)})`,
  );
  check(
    getLogicReadHealth() === initial,
    "TASK-483 health: snapshot identity stable while unchanged (useSyncExternalStore-safe)",
  );
  check(
    LOGIC_READ_EXPORTS.graph === "get_logic_graph" &&
      LOGIC_READ_EXPORTS.logState === "get_logic_log_state" &&
      LOGIC_READ_EXPORTS.descriptors === "get_node_descriptors" &&
      (LOGIC_EXPORT_NAMES as readonly string[]).includes(
        LOGIC_READ_EXPORTS.graph,
      ),
    "TASK-483 health: read exports are members of the single TASK-459 catalog (no second catalog)",
  );
  // Pure derivation: connect-detection absence beats a runtime outcome.
  check(
    logicReadHealthEntry(
      "graph",
      { available: false, missing: ["get_logic_graph"] },
      { status: "failed", cause: "boom" },
    ).status === "unavailable",
    "TASK-483 health: detection absence dominates runtime outcome",
  );
  check(
    logicReadHealthEntry(
      "graph",
      { available: true, missing: [] },
      { status: "failed", cause: "boom" },
    ).status === "failed",
    "TASK-483 health: runtime failure surfaces when detection is available",
  );

  let notifications = 0;
  const unsubscribe = subscribeLogicReadHealth(() => {
    notifications += 1;
  });
  const originalError = console.error;
  const logged: string[] = [];
  console.error = (...args: unknown[]) => {
    logged.push(args.map(String).join(" "));
  };
  try {
    // Connect with a complete module: every read available, no cause.
    noteLogicCapability({ available: true, missing: [] });
    const connected = getLogicReadHealth();
    check(
      connected.graph.status === "available" &&
        connected.graph.cause === null &&
        connected.logState.status === "available" &&
        connected.descriptors.status === "available",
      `TASK-483 health: complete connect reports every read available (got ${JSON.stringify(connected)})`,
    );
    check(
      connected !== initial && notifications >= 1,
      "TASK-483 health: connect publishes a fresh snapshot and notifies subscribers",
    );

    // Same failure reported repeatedly (three mounted hooks reading):
    // ONE aggregated log line, subscribers notified once per change.
    const afterConnect = notifications;
    noteLogicReadOutcome("graph", { status: "failed", cause: "boom" });
    noteLogicReadOutcome("graph", { status: "failed", cause: "boom" });
    noteLogicReadOutcome("graph", { status: "failed", cause: "boom" });
    check(
      logged.length === 1 && logged[0].includes("boom"),
      `TASK-483 health: repeated identical failure logs once, aggregated (got ${JSON.stringify(logged)})`,
    );
    check(
      notifications === afterConnect + 1 &&
        getLogicReadHealth().graph.status === "failed" &&
        getLogicReadHealth().graph.cause === "boom",
      "TASK-483 health: one notification per outcome change; failed cause retained",
    );
    check(
      getLogicReadHealth().logState.status === "available",
      "TASK-483 health: graph failure does not taint the log-state capability",
    );

    // Runtime absence (binding destroyed after connect): unavailable
    // with its cause, and no new error log — hooks stay silent.
    noteLogicReadOutcome("descriptors", {
      status: "unavailable",
      cause: "get_node_descriptors export not available",
    });
    check(
      logged.length === 1 &&
        getLogicReadHealth().descriptors.status === "unavailable" &&
        getLogicReadHealth().descriptors.cause ===
          "get_node_descriptors export not available",
      "TASK-483 health: runtime absence is per-capability unavailable, without repeated logs",
    );

    // Recovery: clearing the outcome restores available with no cause.
    noteLogicReadOutcome("graph", null);
    noteLogicReadOutcome("descriptors", null);
    check(
      getLogicReadHealth().graph.status === "available" &&
        getLogicReadHealth().graph.cause === null &&
        getLogicReadHealth().descriptors.status === "available",
      "TASK-483 health: clearing outcomes recovers availability",
    );

    // Reconnect with a partial module: detection absence wins for
    // that read only; stale runtime outcomes are dropped.
    noteLogicReadOutcome("graph", { status: "failed", cause: "stale" });
    noteLogicCapability({
      available: false,
      missing: ["get_logic_log_state"],
    });
    const partial = getLogicReadHealth();
    check(
      partial.logState.status === "unavailable" &&
        partial.logState.cause === "get_logic_log_state export not available" &&
        partial.graph.status === "available" &&
        partial.descriptors.status === "available",
      `TASK-483 health: reconnect re-derives per capacity and drops stale outcomes (got ${JSON.stringify(partial)})`,
    );
  } finally {
    console.error = originalError;
    unsubscribe();
  }
  // Restore the module-level episode for later proofs in this process.
  noteLogicCapability({ available: true, missing: [] });
}

// ── TASK-495: data + health as one atomic, shared observation ────────────

function deferred495<T>(): {
  promise: Promise<T>;
  resolve: (v: T) => void;
  reject: (e: unknown) => void;
} {
  let resolve!: (v: T) => void;
  let reject!: (e: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

async function proofLogicObservation495(): Promise<void> {
  const originalError = console.error;
  const logged: string[] = [];
  console.error = (...args: unknown[]) => {
    logged.push(args.map(String).join(" "));
  };
  try {
    noteLogicCapability({ available: true, missing: [] });

    // Baseline payload published through the shared observation.
    const t0 = beginLogicRead("graph");
    check(
      publishLogicRead("graph", t0, { kind: "set", value: "v1" }, null),
      "TASK-495 observation: fresh token publishes data+available",
    );
    check(
      getLogicReadObservation("graph").data === "v1" &&
        getLogicReadObservation("graph").health.status === "available",
      "TASK-495 observation: snapshot carries data and health together",
    );
    check(
      getLogicReadObservation("graph") === getLogicReadObservation("graph"),
      "TASK-495 observation: snapshot identity stable while unchanged",
    );

    // Single-flight: three concurrent consumers (App/inspector/editor
    // mount wave) share ONE effective load. Before TASK-495 the same
    // wave issued 3 bridge hits per capability (one per instance).
    let loaderCalls = 0;
    const gate = deferred495<string>();
    const loader = async (): Promise<string> => {
      loaderCalls += 1;
      return gate.promise;
    };
    const started = Date.now();
    const joins = [
      joinLogicRead("logState", loader),
      joinLogicRead("logState", loader),
      joinLogicRead("logState", loader),
    ];
    check(
      joins[0].token === joins[1].token && joins[1].token === joins[2].token,
      "TASK-495 single-flight: concurrent joiners share one token",
    );
    setTimeout(() => gate.resolve("log-v1"), 40);
    const values = await Promise.all(joins.map((j) => j.promise));
    const wallMs = Date.now() - started;
    check(
      loaderCalls === 1 &&
        values.every((v) => v === "log-v1") &&
        publishLogicRead(
          "logState",
          joins[0].token,
          { kind: "set", value: values[0] },
          null,
        ) &&
        getLogicReadObservation("logState").data === "log-v1",
      `TASK-495 single-flight: 3 consumers, 1 loader hit (got ${loaderCalls})`,
    );
    console.log(
      `TASK-495 measure: mount-wave hits before=3/capability after=${loaderCalls}/capability, join wall=${wallMs}ms (3 serial loads >=120ms)`,
    );
    check(
      wallMs < 120,
      `TASK-495 single-flight: joined wall ${wallMs}ms beats serial loads`,
    );

    // Stale success cannot clear a recent failure nor overwrite data.
    const stale = beginLogicRead("graph");
    const recent = beginLogicRead("graph");
    check(
      !isCurrentLogicRead(stale) && isCurrentLogicRead(recent),
      "TASK-495 freshness: only the newest token is current",
    );
    publishLogicRead(
      "graph",
      recent,
      { kind: "keep" },
      {
        status: "failed",
        cause: "boom495",
      },
    );
    const staleAccepted = publishLogicRead(
      "graph",
      stale,
      { kind: "set", value: "stale-data" },
      null,
    );
    check(
      staleAccepted === false &&
        getLogicReadObservation("graph").data === "v1" &&
        getLogicReadObservation("graph").health.status === "failed" &&
        getLogicReadObservation("graph").health.cause === "boom495",
      "TASK-495 staleness: late success publishes nothing; recent failure and last data stand",
    );

    // Atomicity: one publish changing data AND health notifies once,
    // with no intermediate new-data/old-health snapshot.
    const seen: string[] = [];
    const unsubscribe = subscribeLogicReadObservation(() => {
      const obs = getLogicReadObservation("graph");
      seen.push(`${String(obs.data)}|${obs.health.status}`);
    });
    const tAtomic = beginLogicRead("graph");
    publishLogicRead("graph", tAtomic, { kind: "set", value: "v2" }, null);
    check(
      JSON.stringify(seen) === JSON.stringify(["v2|available"]),
      `TASK-495 atomicity: recovery publishes once, consistently (got ${JSON.stringify(seen)})`,
    );
    seen.length = 0;
    const tAtomic2 = beginLogicRead("graph");
    publishLogicRead(
      "graph",
      tAtomic2,
      { kind: "set", value: "v3" },
      {
        status: "failed",
        cause: "boom496",
      },
    );
    check(
      JSON.stringify(seen) === JSON.stringify(["v3|failed"]),
      `TASK-495 atomicity: data+failed appear together, never new data under old health (got ${JSON.stringify(seen)})`,
    );
    unsubscribe();

    // Unavailable clears the payload in the same publication.
    const tUnavail = beginLogicRead("graph");
    publishLogicRead(
      "graph",
      tUnavail,
      { kind: "clear" },
      { status: "unavailable", cause: "get_logic_graph export not available" },
    );
    const unavailObs = getLogicReadObservation("graph");
    check(
      unavailObs.data === undefined &&
        unavailObs.health.status === "unavailable",
      "TASK-495 unavailable: payload cleared beside unavailable health",
    );

    // Empty is its own type-level state: available health, null payload.
    const tEmpty = beginLogicRead("graph");
    publishLogicRead("graph", tEmpty, { kind: "set", value: null }, null);
    const emptyObs = getLogicReadObservation("graph");
    check(
      emptyObs.data === null &&
        emptyObs.health.status === "available" &&
        emptyObs.health.cause === null,
      "TASK-495 empty: available + null payload, distinct from unavailable/failed",
    );

    // Force supersedes an in-flight load (post-mutation refresh).
    let firstCalls = 0;
    let secondCalls = 0;
    const gate1 = deferred495<string>();
    const first = joinLogicRead("descriptors", async () => {
      firstCalls += 1;
      return gate1.promise;
    });
    const second = joinLogicRead(
      "descriptors",
      async () => {
        secondCalls += 1;
        return "desc-v2";
      },
      { force: true },
    );
    check(
      firstCalls === 1 &&
        secondCalls === 1 &&
        first.token !== second.token &&
        !isCurrentLogicRead(first.token),
      "TASK-495 force: superseding load starts, in-flight token orphaned",
    );
    gate1.resolve("desc-stale");
    await first.promise;
    check(
      publishLogicRead(
        "descriptors",
        first.token,
        { kind: "set", value: "desc-stale" },
        null,
      ) === false,
      "TASK-495 force: orphaned pre-mutation response cannot publish",
    );
    const secondValue = await second.promise;
    publishLogicRead(
      "descriptors",
      second.token,
      { kind: "set", value: secondValue },
      null,
    );
    check(
      getLogicReadObservation("descriptors").data === "desc-v2",
      "TASK-495 force: post-mutation load publishes",
    );

    // Reconnect epoch: old tokens die, payloads drop, health re-derives.
    const preEpoch = beginLogicRead("graph");
    const epochBefore = getLogicConnectionEpoch();
    noteLogicCapability({ available: true, missing: [] });
    const reconnected = getLogicReadObservation("graph");
    check(
      getLogicConnectionEpoch() === epochBefore + 1 &&
        !isCurrentLogicRead(preEpoch) &&
        publishLogicRead(
          "graph",
          preEpoch,
          { kind: "set", value: "ghost" },
          null,
        ) === false &&
        reconnected.data === undefined &&
        reconnected.health.status === "available",
      "TASK-495 epoch: reconnect invalidates tokens and clears payloads",
    );
    check(
      getLogicReadHealth().graph.status === "available" &&
        getLogicReadHealth().descriptors.status === "available",
      "TASK-495 epoch: TASK-483 health snapshot stays coherent with observations",
    );
  } finally {
    console.error = originalError;
    noteLogicCapability({ available: true, missing: [] });
  }
}

// ── TASK-511: activation intent separate from reads/capability ─────────

async function proofLogicActivation511(): Promise<void> {
  noteLogicCapability({ available: true, missing: [] });
  const tBase = beginLogicRead("graph");
  publishLogicRead("graph", tBase, { kind: "set", value: "prev-graph" }, null);

  // (1) A read/poll during an in-flight open does not invalidate the
  // intent; on completion only the opened asset publishes, and a
  // read minted before that publication can no longer overwrite it.
  const intentA = beginLogicActivation("asset-a");
  const readDuringOpen = beginLogicRead("graph");
  check(
    publishLogicRead(
      "graph",
      readDuringOpen,
      { kind: "set", value: "prev-graph-2" },
      null,
    ) && isCurrentLogicActivation(intentA),
    "TASK-511 intent: refresh during open publishes its read without invalidating the intent",
  );
  const lateRead = beginLogicRead("graph");
  check(
    publishLogicActivation(intentA, "opened-a") &&
      getLogicReadObservation("graph").data === "opened-a" &&
      getLogicReadObservation("graph").health.status === "available" &&
      getPendingLogicActivation() === null,
    "TASK-511 intent: opened asset publishes once completion lands",
  );
  check(
    publishLogicRead(
      "graph",
      lateRead,
      { kind: "set", value: "stale-read" },
      null,
    ) === false && getLogicReadObservation("graph").data === "opened-a",
    "TASK-511 intent: pre-activation read token cannot overwrite the opened graph",
  );
  check(
    publishLogicActivation(intentA, "opened-a-again") === false &&
      getLogicReadObservation("graph").data === "opened-a",
    "TASK-511 intent: same intent never applies twice",
  );

  // (2) Two navigations in flight: only the latest intent applies.
  const intentB1 = beginLogicActivation("asset-b1");
  const intentB2 = beginLogicActivation("asset-b2");
  check(
    publishLogicActivation(intentB1, "opened-b1") === false &&
      getLogicReadObservation("graph").data === "opened-a" &&
      isCurrentLogicActivation(intentB2),
    "TASK-511 intent: superseded intent publishes nothing, newer intent stands",
  );
  check(
    publishLogicActivation(intentB2, "opened-b2") &&
      getLogicReadObservation("graph").data === "opened-b2",
    "TASK-511 intent: latest navigation applies",
  );

  // (3) A token of another capability never publishes this slot.
  const tokenLogState = beginLogicRead("logState");
  const tokenGraph = beginLogicRead("graph");
  check(
    publishLogicRead(
      "graph",
      tokenLogState,
      { kind: "set", value: "polluted" },
      null,
    ) === false &&
      publishLogicRead(
        "logState",
        tokenGraph,
        { kind: "set", value: "polluted" },
        null,
      ) === false &&
      getLogicReadObservation("graph").data === "opened-b2",
    "TASK-511 token: cross-capability tokens are rejected, slot unpolluted",
  );

  // (4) Deferred open across a capability recovery: the intent
  // survives the reconnect named (dead-connection result rejected),
  // then applies exactly once when re-applied after recovery.
  const gate = deferred495<string>();
  const intentC = beginLogicActivation("asset-c");
  const openResult = gate.promise.then((body) =>
    publishLogicActivation(intentC, body),
  );
  const epochBefore = getLogicConnectionEpoch();
  noteLogicCapability({ available: true, missing: [] });
  gate.resolve("opened-c-dead-connection");
  check(
    (await openResult) === false &&
      getLogicConnectionEpoch() === epochBefore + 1 &&
      getPendingLogicActivation() === intentC &&
      !isCurrentLogicActivation(intentC),
    "TASK-511 recovery: stale-epoch result rejected, intent retained pending by name",
  );
  const intentCRetry = beginLogicActivation("asset-c");
  check(
    publishLogicActivation(intentCRetry, "opened-c") &&
      getLogicReadObservation("graph").data === "opened-c" &&
      getPendingLogicActivation() === null,
    "TASK-511 recovery: re-applied intent publishes once after recovery",
  );
  check(
    publishLogicActivation(intentCRetry, "opened-c-twice") === false,
    "TASK-511 recovery: recovered navigation never applies twice",
  );

  // (5) Explicit abandonment: named, and the intent can no longer apply.
  const intentD = beginLogicActivation("asset-d");
  check(
    abandonLogicActivation(intentD) &&
      !abandonLogicActivation(intentD) &&
      publishLogicActivation(intentD, "opened-d") === false &&
      getLogicReadObservation("graph").data === "opened-c",
    "TASK-511 abandon: explicit abandonment clears the intent; late publish rejected",
  );

  // (6) A recent failure is not cleared by a stale read, and an
  // accepted activation (the newest user fact) recovers health.
  const recentFail = beginLogicRead("graph");
  publishLogicRead(
    "graph",
    recentFail,
    { kind: "keep" },
    { status: "failed", cause: "boom511" },
  );
  const intentE = beginLogicActivation("asset-e");
  check(
    publishLogicActivation(intentE, "opened-e") &&
      getLogicReadObservation("graph").data === "opened-e" &&
      getLogicReadObservation("graph").health.status === "available",
    "TASK-511 health: accepted activation publishes opened graph with recovered health",
  );
  noteLogicCapability({ available: true, missing: [] });
}

// ── TASK-595: degraded bridge (missing get_logic_graph) ────────────────────

function proofLogicDegradedRecovery595(): void {
  const originalError = console.error;
  const logged: string[] = [];
  console.error = (...args: unknown[]) => {
    logged.push(args.map(String).join(" "));
  };
  try {
    noteLogicCapability({ available: true, missing: [] });
    let notifications = 0;
    const unsubscribe = subscribeLogicReadHealth(() => {
      notifications += 1;
    });
    try {
      // AC1: the same absence reported by every mounted reader (three
      // fresh reads publishing the identical unavailable outcome) is
      // ONE health publication with the naming cause — subscribers are
      // not re-notified and nothing is logged per attempt, so a
      // degraded editor cannot spin an error loop.
      for (let i = 0; i < 3; i += 1) {
        const token = beginLogicRead("graph");
        publishLogicRead(
          "graph",
          token,
          { kind: "clear" },
          {
            status: "unavailable",
            cause: "get_logic_graph export not available",
          },
        );
      }
      check(
        notifications === 1 &&
          getLogicReadHealth().graph.status === "unavailable" &&
          getLogicReadHealth().graph.cause ===
            "get_logic_graph export not available",
        `TASK-595 AC1: repeated absence publishes once with named cause (got ${notifications} notifications, ${JSON.stringify(getLogicReadHealth().graph)})`,
      );
      check(
        logged.length === 0,
        `TASK-595 AC1: unavailable repeats log nothing (got ${JSON.stringify(logged)})`,
      );
      check(
        getLogicReadHealth().logState.status === "available" &&
          getLogicReadHealth().descriptors.status === "available",
        "TASK-595 AC1: single-export absence taints only the graph capability",
      );

      // AC2 (store half): when the bridge recovers (complete module),
      // health re-derives to available with no stale cause, and a fresh
      // accepted read publishes the recovered payload beside it.
      noteLogicCapability({ available: true, missing: [] });
      check(
        getLogicReadHealth().graph.status === "available" &&
          getLogicReadHealth().graph.cause === null,
        "TASK-595 AC2: recovered capability clears the unavailable cause",
      );
      const token = beginLogicRead("graph");
      check(
        publishLogicRead(
          "graph",
          token,
          { kind: "set", value: "recovered-graph" },
          null,
        ) &&
          getLogicReadObservation("graph").data === "recovered-graph" &&
          getLogicReadObservation("graph").health.status === "available",
        "TASK-595 AC2: post-recovery read publishes payload with available health",
      );
    } finally {
      unsubscribe();
    }
  } finally {
    console.error = originalError;
    noteLogicCapability({ available: true, missing: [] });
  }
}

// ── TASK-623: typed WASM throws through the bridge-local parser ────────────

async function proofTypedWasmErrorBridge623(): Promise<void> {
  // A Rust `error_object()` throw (revision conflict, golden shape)
  // reaches the gateway consumer as the frozen `{error, code}` pair:
  // message verbatim, stable Rust code discriminating. The parser
  // (`typed-wasm-error.ts`) additionally conserves expected/actual
  // revision — asserted over the wire-contract golden in the WebMCP
  // node proof; the gateway surface itself is unchanged.
  const conflictMessage =
    "proposal revision conflict: expected base 3:scene-1, actual 4:scene-1; refusing to apply stale proposal";
  const conflictRun = createEditorGateway({
    playground_run_graphic: () => {
      throw JSON.stringify({
        code: "revision_conflict",
        message: conflictMessage,
        expected_revision: "3:scene-1",
        actual_revision: "4:scene-1",
      });
    },
  });
  const conflictResult = await conflictRun.runPlaygroundFlow({ flow_id: "f" });
  check(!conflictResult.ok, "TASK-623 gateway: typed revision_conflict errors");
  eq(
    conflictResult.ok ? null : conflictResult.error,
    conflictMessage,
    "TASK-623 gateway: typed message conserved verbatim",
  );
  eq(
    conflictResult.ok ? null : conflictResult.code,
    "revision_conflict",
    "TASK-623 gateway: typed code conserved (Rust ErrorCode string)",
  );

  // Recovery-required throw (TASK-421): code/message stay verbatim
  // on the gateway surface; consumers branch on `code`, never text.
  const recoveryMessage =
    "apply failed at op 1: apply of ChangeSet 'cs1' failed: RECOVERY REQUIRED: rollback failed";
  const recoveryRun = createEditorGateway({
    playground_run_graphic: () => {
      throw JSON.stringify({
        code: "apply_failed",
        message: recoveryMessage,
        index: 1,
        reason: "apply of ChangeSet 'cs1' failed: RECOVERY REQUIRED",
        cause: "injected gallery failure on call 2",
        recovery_required: true,
        divergent_resources: [
          {
            index: 0,
            target_path: "scenes/a.scene.json",
            error: "injected gallery failure on call 3",
          },
        ],
      });
    },
  });
  const recoveryResult = await recoveryRun.runPlaygroundFlow({ flow_id: "f" });
  check(!recoveryResult.ok, "TASK-623 gateway: recovery throw errors");
  eq(
    recoveryResult.ok ? null : recoveryResult.code,
    "apply_failed",
    "TASK-623 gateway: recovery throw keeps apply_failed code",
  );

  // Legacy plain-string throw: raw text, no code (pre-336 behaviour).
  const plainRun = createEditorGateway({
    playground_run_graphic: () => {
      throw "boom plain";
    },
  });
  const plainResult = await plainRun.runPlaygroundFlow({ flow_id: "f" });
  check(!plainResult.ok, "TASK-623 gateway: plain throw errors");
  eq(
    plainResult.ok ? null : plainResult.error,
    "boom plain",
    "TASK-623 gateway: plain throw keeps raw text",
  );
  eq(
    plainResult.ok ? "present" : plainResult.code,
    undefined,
    "TASK-623 gateway: plain throw carries no code",
  );
}

// ── TASK-710: typed map, typed indisponibilidad, registry presence ─────────

async function proofTypedGatewayContract710(): Promise<void> {
  const registry = getEngineBridge() as Record<string, unknown>;
  registry["load_schema"] = (typeId: string) =>
    JSON.stringify({ type_id: typeId });
  const globals = globalThis as unknown as Record<string, unknown>;
  let stubbedWindow = false;
  if (typeof globals["window"] === "undefined") {
    globals["window"] = globals;
    stubbedWindow = true;
  }
  __resetEditorGatewayForTests();
  try {
    check(
      hasBridgeExport("load_schema"),
      "TASK-710 presence: registered binding reports present",
    );
    check(
      !hasBridgeExport("get_validation_issues_wasm"),
      "TASK-710 presence: absent binding reports absent (not present-looking)",
    );
    const typed = getBridgeFnTyped("load_schema");
    check(
      typeof typed === "function",
      "TASK-710 typed resolver: present binding resolves to its callable",
    );
    eq(
      await typed!("editor.X"),
      JSON.stringify({ type_id: "editor.X" }),
      "TASK-710 typed resolver: declared string arg/return carried",
    );
    check(
      getBridgeFnTyped("get_validation_issues_wasm") === undefined,
      "TASK-710 typed resolver: absent binding resolves undefined",
    );

    // Throw lanes: typed indisponibilidad, historical message kept.
    let asyncError: unknown = null;
    try {
      await callBridge("get_validation_issues_wasm");
    } catch (e) {
      asyncError = e;
    }
    check(
      asyncError instanceof BridgeExportUnavailableError &&
        asyncError.code === EXPORT_NOT_AVAILABLE_CODE &&
        asyncError.exportName === "get_validation_issues_wasm" &&
        asyncError.message ===
          "get_validation_issues_wasm export not available" &&
        isBridgeExportUnavailableError(asyncError) &&
        isExportUnavailableError(asyncError.message),
      "TASK-710 callBridge: missing binding throws typed export_not_available (text lane preserved)",
    );
    let syncError: unknown = null;
    try {
      callBridgeSync("list_schemas");
    } catch (e) {
      syncError = e;
    }
    check(
      isBridgeExportUnavailableError(syncError) &&
        syncError.exportName === "list_schemas",
      "TASK-710 callBridgeSync: missing binding throws the same typed error",
    );
    check(
      isBridgeExportUnavailableError(
        new DiscardExportUnavailableError("discard_scene_changes"),
      ) && !isBridgeExportUnavailableError(new Error("boom")),
      "TASK-710 guard: discard twin passes, plain errors do not",
    );
  } finally {
    delete registry["load_schema"];
    __resetEditorGatewayForTests();
    if (stubbedWindow) delete globals["window"];
  }

  // Registry ownership: non-callables are refused, never present.
  check(
    registerBridgeBinding("task710_probe", () => 1) &&
      hasEngineBridgeExport("task710_probe") &&
      getEngineBridgeExportNames().includes("task710_probe"),
    "TASK-710 registry: callable registration is present in the snapshot",
  );
  const probe = getEngineBridge()["task710_probe"] as () => number;
  eq(probe(), 1, "TASK-710 registry: registered callable runs");
  delete getEngineBridge()["task710_probe"];
  check(
    !registerBridgeBinding("task710_refused", 42) &&
      !hasEngineBridgeExport("task710_refused"),
    "TASK-710 registry: non-function refused (absent export never present)",
  );

  // Generic capability detection behind logic/discard catalogs.
  const cap = detectModuleCapability({ a: () => 1 }, ["a", "b"]);
  check(
    !cap.available && cap.missing.length === 1 && cap.missing[0] === "b",
    "TASK-710 detect: generic detection names only the absent export",
  );

  // Result lanes distinguish indisponibilidad from a real rejection:
  // explicit absence code classifies unavailable; an explicit core
  // code wins even when its text quotes the legacy wording.
  const missingLane = await createEditorGateway({}).runPlaygroundFlow({});
  check(
    !missingLane.ok &&
      missingLane.code === EXPORT_NOT_AVAILABLE_CODE &&
      isExportUnavailableError(missingLane.error, missingLane.code),
    "TASK-710 gateway lane: missing export is coded export_not_available",
  );
  const rejectedLane = await createEditorGateway({
    playground_run_graphic: () => {
      throw JSON.stringify({
        code: "invalid_input",
        message:
          "playground_run_graphic export not available: core rejected the input",
      });
    },
  }).runPlaygroundFlow({});
  check(
    !rejectedLane.ok &&
      rejectedLane.code === "invalid_input" &&
      !isExportUnavailableError(rejectedLane.error, rejectedLane.code),
    "TASK-710 gateway lane: explicit core rejection stays a rejection, not indisponibilidad",
  );
}

// ── run ────────────────────────────────────────────────────────────────────

async function main(): Promise<void> {
  const bridgeProbe: WindowWithBridge = {};
  check(
    typeof bridgeProbe.load_schema === "undefined",
    "proof harness: empty bridge probe",
  );
  await proofGatewayDecoding();
  await proofTypedCallBridge();
  await proofTypedWasmErrorBridge623();
  proofLogicCapabilityAndClassifier();
  proofLogicReadHealth();
  await proofLogicObservation495();
  await proofLogicActivation511();
  proofLogicDegradedRecovery595();
  await proofTypedGatewayContract710();
  console.log(`BRIDGE-CALL NODE PROOF: PASS (${assertions} assertions)`);
}

main().catch((error: unknown) => {
  console.error(error);
  process.exit(1);
});
