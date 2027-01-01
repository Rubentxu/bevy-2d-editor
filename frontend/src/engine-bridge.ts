import {
  opfsDeleteFile,
  opfsExists,
  opfsListFiles,
  opfsListTree,
  opfsLoadBinary,
  opfsLoadFile,
  opfsSaveAtomic,
  opfsSaveBinary,
  opfsSaveFile,
} from "./opfs-bridge";
import { subscribe as subscribeHotReload } from "./services/hot-reload";
import { getEditorMode } from "./editorModeBridge";

const CMD_MOVE_SPRITE = 1;
const EVT_SPRITE_POSITION = 1;
const EVT_FPS = 2;

let wasm: any = null;
const wasmMemory: WebAssembly.Memory | null = null;
let cmdView: DataView | null = null;
let evtView: DataView | null = null;
let lastMemSize = 0;
let frameCallback: ((type: number, payload: DataView) => void) | null = null;

// Hot-reload: subscribed to the TS event bus, calls Rust WASM exports
let unsubSource: (() => void) | null = null;
let unsubAsset: (() => void) | null = null;

// ── Registry (TASK-710 segregation) ─────────────────────────────────────
// This module keeps four distinct owners, explicitly separated:
// - registry (this section): `bridgeApi` + typed presence/registration;
//   consumed by import (EditorGateway/services), never via `window`.
// - boot: `initEngine`/`doInitEngine` + readiness state (further below).
// - storage: OPFS delegates to `./opfs-bridge` (installed on `window`
//   only because Rust externs consume them there).
// - bus/test seam: hot-reload subscribes via `./services/hot-reload`;
//   `window.__editorTest__` is built by `editorTestNamespace()` (DEV only).
// In production the only window globals are the Rust contract
// (`window.opfs_*`, `window.onFrameEnd`) plus the readiness flag
// `window.__bevyEngineStarted`; the handshake (`engineReady` /
// `waitForEditorReady`) is unchanged by TASK-710.
const bridgeApi: Record<string, unknown> = {};

/** Internal bridge registry -- the import seam for EditorGateway/services. */
export function getEngineBridge(): Record<string, unknown> {
  return bridgeApi;
}

/**
 * Register one callable binding. Refuses non-functions: an absent
 * WASM export is never registered as present (TASK-459/697 pattern,
 * generalized TASK-710), so presence in the registry always means
 * "callable". Returns whether the binding was registered. The
 * boolean readiness flag (`__bevyEngineStarted`) is the one
 * deliberate non-callable registry entry, assigned directly at the
 * handshake site in `doInitEngine`.
 */
export function registerBridgeBinding(name: string, fn: unknown): boolean {
  if (typeof fn !== "function") return false;
  bridgeApi[name] = fn;
  return true;
}

/** True when the registry holds a callable under `name`. */
export function hasEngineBridgeExport(name: string): boolean {
  return typeof bridgeApi[name] === "function";
}

/** Snapshot of the callable binding names currently registered. */
export function getEngineBridgeExportNames(): string[] {
  return Object.keys(bridgeApi).filter(
    (name) => typeof bridgeApi[name] === "function",
  );
}

/** Call a registered binding by name (engine-bridge internal seam). */
function callBridgeLocal<T>(name: string, ...args: unknown[]): T {
  const fn = bridgeApi[name];
  if (typeof fn !== "function") {
    throw new Error(`bridge binding ${name} unavailable`);
  }
  return (fn as (...a: unknown[]) => T)(...args);
}

// TASK-459: real logic capability of the loaded WASM module. The
// logic wrappers below are registered only when the matching
// interior export is actually present in the loaded module, so an
// incomplete module can no longer expose a callable-looking
// exterior binding whose call explodes with a `TypeError`. A
// missing interior export stays absent in the registry and flows
// through the existing capability-unavailable lane (TASK-442:
// `"<name> export not available"` / `export_not_available`);
// scene editing is independent and keeps working.
export const LOGIC_EXPORT_NAMES = [
  "dispatch_logic_command",
  "undo_logic",
  "redo_logic",
  "get_logic_log_state",
  "get_logic_graph",
  "create_logic_graph_asset",
  "open_logic_graph_asset",
  "list_logic_graph_assets",
  "get_logic_graph_catalog_revision",
  "get_node_descriptors",
  "register_logic_graph_wasm",
] as const;

export interface LogicCapability {
  available: boolean;
  missing: string[];
}

let logicCapability: LogicCapability = {
  available: false,
  missing: [...LOGIC_EXPORT_NAMES],
};
let logicUnavailableNotified = false;

/**
 * TASK-710: generic module-capability detection shared by the
 * logic (TASK-459) and discard (TASK-697) catalogs: which of
 * `names` does this module expose as functions? Absent exports
 * stay absent downstream — never registered as present.
 */
export function detectModuleCapability(
  mod: Record<string, unknown> | null | undefined,
  names: readonly string[],
): { available: boolean; missing: string[] } {
  const missing = names.filter((name) => typeof mod?.[name] !== "function");
  return { available: missing.length === 0, missing };
}

/** Pure detection: which interior logic exports does this module expose? */
export function detectLogicCapability(
  mod: Record<string, unknown> | null | undefined,
): LogicCapability {
  return detectModuleCapability(mod, LOGIC_EXPORT_NAMES);
}

/** Capability detected for the currently connected module. */
export function getLogicCapability(): LogicCapability {
  return {
    available: logicCapability.available,
    missing: [...logicCapability.missing],
  };
}

// TASK-697 (R26 b06): discard capability of the loaded WASM module.
// Discard has the opposite effect of commit — it reverts a scene to
// its saved baseline instead of persisting the dirty focus — so a
// missing discard export must NEVER degrade to `scene_switch_commit`
// (the pre-697 fallback confirmed exactly the wrong effect). The
// bindings below are registered only when the loaded module actually
// exports them (TASK-459 pattern); an absent export stays absent in
// the registry and `services/scenes.ts` surfaces the typed
// `DiscardExportUnavailableError` before any mutation runs, leaving
// the draft and the caller's guard dialog untouched.
export const DISCARD_EXPORT_NAMES = [
  "scene_discard_and_switch",
  "discard_scene_changes",
] as const;

export type DiscardExportName = (typeof DISCARD_EXPORT_NAMES)[number];

export interface DiscardCapability {
  available: boolean;
  missing: string[];
}

/** Pure detection: which discard exports does this module expose? */
export function detectDiscardCapability(
  mod: Record<string, unknown> | null | undefined,
): DiscardCapability {
  return detectModuleCapability(mod, DISCARD_EXPORT_NAMES);
}

/**
 * Typed capability-unavailable error for a missing discard binding.
 * `code` mirrors `EXPORT_NOT_AVAILABLE_CODE` in
 * `services/EditorGateway.ts` (kept as a literal here to avoid an
 * import cycle: the gateway imports this module); the human text
 * keeps the historical `"<name> export not available"` wording so
 * the existing capability-unavailable lanes keep matching.
 */
export class DiscardExportUnavailableError extends Error {
  readonly code = "export_not_available";
  readonly exportName: string;

  constructor(exportName: string) {
    super(`${exportName} export not available`);
    this.name = "DiscardExportUnavailableError";
    this.exportName = exportName;
  }
}

/**
 * Build the discard bridge bindings for a loaded module: one
 * wrapper per export the module actually provides, each routed
 * through `emitOnSuccess` like its sibling registry mutations.
 * A module without a discard export yields no binding for it —
 * never a commit fallback.
 */
export function createDiscardBridgeBindings(
  mod: Record<string, unknown> | null | undefined,
  emitOnSuccess: <T>(result: T) => T,
): Record<string, (id: string) => unknown> {
  return createConditionalBindings(mod, DISCARD_EXPORT_NAMES, (fn, id) =>
    emitOnSuccess(fn(id)),
  );
}

/**
 * TASK-710: generic conditional-binding factory — one wrapper per
 * export the module actually provides, none for absent exports.
 * `wrap` receives the verified module function and the call args.
 */
export function createConditionalBindings(
  mod: Record<string, unknown> | null | undefined,
  names: readonly string[],
  wrap: (fn: (id: string) => unknown, id: string) => unknown,
): Record<string, (id: string) => unknown> {
  const bindings: Record<string, (id: string) => unknown> = {};
  const missing = new Set(detectModuleCapability(mod, names).missing);
  for (const name of names) {
    if (missing.has(name)) continue;
    const fn = mod?.[name] as (id: string) => unknown;
    bindings[name] = (id: string) => wrap(fn, id);
  }
  return bindings;
}

// TASK-483: per-capability read health for the logic reading surface
// (graph / log state / node descriptors). The three exports below are
// members of the single TASK-459 catalog above — this mapping only
// names which capability each read feeds; there is no second catalog
// of export names. Availability is derived from the TASK-459
// detection (`logicCapability.missing`); runtime read outcomes
// (binding destroyed after connect, or a thrown read) are recorded
// per capability via `noteLogicReadOutcome`. One shared snapshot is
// observed by App, the inspector and the logic editor through
// `useSyncExternalStore`, so a missing export is represented once
// per capability with an aggregated cause instead of one console
// error per mounted hook per attempt.
export const LOGIC_READ_EXPORTS = {
  graph: "get_logic_graph",
  logState: "get_logic_log_state",
  descriptors: "get_node_descriptors",
} as const;

export type LogicReadCapability = keyof typeof LOGIC_READ_EXPORTS;

export type LogicReadStatus = "available" | "unavailable" | "failed";

export interface LogicReadHealthEntry {
  status: LogicReadStatus;
  /** Aggregated cause; `null` while available. */
  cause: string | null;
}

export type LogicReadHealth = Record<LogicReadCapability, LogicReadHealthEntry>;

export interface LogicReadOutcome {
  status: "unavailable" | "failed";
  cause: string;
}

/**
 * Pure derivation of one capability's health: connect-detection
 * absence dominates (cause names the missing export); otherwise the
 * recorded runtime outcome stands; otherwise the read is available
 * (an empty payload — no graph open, no descriptors — is a
 * legitimate available state, distinguished by the data itself).
 */
export function logicReadHealthEntry(
  cap: LogicReadCapability,
  capability: LogicCapability,
  outcome?: LogicReadOutcome,
): LogicReadHealthEntry {
  const exportName = LOGIC_READ_EXPORTS[cap];
  if (capability.missing.includes(exportName)) {
    return {
      status: "unavailable",
      cause: `${exportName} export not available`,
    };
  }
  if (outcome) return { status: outcome.status, cause: outcome.cause };
  return { status: "available", cause: null };
}

let logicReadOutcomes: Partial<Record<LogicReadCapability, LogicReadOutcome>> =
  {};
const logicReadListeners = new Set<() => void>();
let logicReadHealthCache: LogicReadHealth | null = null;

function invalidateLogicReadHealth(): void {
  logicReadHealthCache = null;
  for (const listener of logicReadListeners) listener();
}

/** Shared logic-read health snapshot (stable identity while unchanged). */
export function getLogicReadHealth(): LogicReadHealth {
  if (!logicReadHealthCache) {
    logicReadHealthCache = {
      graph: logicReadHealthEntry(
        "graph",
        logicCapability,
        logicReadOutcomes.graph,
      ),
      logState: logicReadHealthEntry(
        "logState",
        logicCapability,
        logicReadOutcomes.logState,
      ),
      descriptors: logicReadHealthEntry(
        "descriptors",
        logicCapability,
        logicReadOutcomes.descriptors,
      ),
    };
  }
  return logicReadHealthCache;
}

/** Subscribe to logic-read health changes (React `useSyncExternalStore`). */
export function subscribeLogicReadHealth(listener: () => void): () => void {
  logicReadListeners.add(listener);
  return () => {
    logicReadListeners.delete(listener);
  };
}

/**
 * Record (or clear, with `null`) one capability's runtime read
 * outcome. Identical repeats are silent no-ops: three mounted hooks
 * reporting the same failure produce one aggregated log line (for
 * `failed`; `unavailable` is carried by the health snapshot itself,
 * beside the single connect-episode warning) and one subscriber
 * notification per actual change.
 */
export function noteLogicReadOutcome(
  cap: LogicReadCapability,
  outcome: LogicReadOutcome | null,
): void {
  applyLogicReadOutcome(cap, outcome);
}

// TASK-495: data + health as ONE atomic observation per capability.
// TASK-483 shared only the health; each mounted hook instance kept its
// own copy of graph/logState/descriptors, so concurrent readers could
// publish new data under old health, preserve divergent data under the
// same health, and a slow stale success could clear a recent failure.
// The store below is the single owner: a read publishes its data slot
// and its health outcome together, guarded by a freshness token
// (per-capability sequence + connection epoch), and concurrent readers
// share one in-flight load per capability (single-flight). Consumers
// subscribe once and always read data and health from the same
// published snapshot. This is not a general cache: slots hold only the
// last accepted observation per logic-read capability, and every
// explicit (forced) refresh re-reads the bridge.
export interface LogicReadToken {
  cap: LogicReadCapability;
  seq: number;
  epoch: number;
}

export type LogicReadDataAction =
  { kind: "set"; value: unknown } | { kind: "clear" } | { kind: "keep" };

export interface LogicReadCapObservation {
  /** Last accepted payload for the capability (`undefined` = none yet / cleared). */
  readonly data: unknown;
  readonly health: LogicReadHealthEntry;
}

let logicConnectionEpoch = 0;
const logicReadSeq: Record<LogicReadCapability, number> = {
  graph: 0,
  logState: 0,
  descriptors: 0,
};
const logicReadData: Partial<Record<LogicReadCapability, unknown>> = {};
const logicReadObservationCache: Partial<
  Record<LogicReadCapability, LogicReadCapObservation>
> = {};
const logicReadObservationListeners = new Set<() => void>();
let logicReadInFlight: Partial<
  Record<
    LogicReadCapability,
    { token: LogicReadToken; promise: Promise<unknown> }
  >
> = {};

/** Connection epoch: bumps on every module (re)connect. */
export function getLogicConnectionEpoch(): number {
  return logicConnectionEpoch;
}

/**
 * Apply one runtime outcome to the shared store (the TASK-483 dedupe
 * and aggregated-logging path). Returns whether anything changed.
 * Observation subscribers are notified after the outcome lands.
 */
function applyLogicReadOutcome(
  cap: LogicReadCapability,
  outcome: LogicReadOutcome | null,
): boolean {
  const current = logicReadOutcomes[cap];
  if (
    (outcome === null && current === undefined) ||
    (outcome !== null &&
      current !== undefined &&
      current.status === outcome.status &&
      current.cause === outcome.cause)
  ) {
    return false;
  }
  if (outcome === null) {
    delete logicReadOutcomes[cap];
  } else {
    logicReadOutcomes[cap] = outcome;
    if (outcome.status === "failed") {
      console.error(
        `[bridge] Logic read "${cap}" failed: ${outcome.cause} ` +
          `(logic reading is degraded for this connection; scene editing remains operational)`,
      );
    }
  }
  delete logicReadObservationCache[cap];
  invalidateLogicReadHealth();
  notifyLogicObservationListeners();
  return true;
}

function notifyLogicObservationListeners(): void {
  for (const listener of [...logicReadObservationListeners]) listener();
}

/** Shared per-capability observation snapshot (stable identity while unchanged). */
export function getLogicReadObservation(
  cap: LogicReadCapability,
): LogicReadCapObservation {
  let cached = logicReadObservationCache[cap];
  if (!cached) {
    cached = {
      data: logicReadData[cap],
      health: logicReadHealthEntry(
        cap,
        logicCapability,
        logicReadOutcomes[cap],
      ),
    };
    logicReadObservationCache[cap] = cached;
  }
  return cached;
}

/** Subscribe to any logic-read observation change (data and/or health). */
export function subscribeLogicReadObservation(
  listener: () => void,
): () => void {
  logicReadObservationListeners.add(listener);
  return () => {
    logicReadObservationListeners.delete(listener);
  };
}

/** Mint a freshness token for a new read of one capability. */
export function beginLogicRead(cap: LogicReadCapability): LogicReadToken {
  return { cap, seq: ++logicReadSeq[cap], epoch: logicConnectionEpoch };
}

/** True only while `token` is the newest read started for its capability in the current connection. */
export function isCurrentLogicRead(token: LogicReadToken): boolean {
  return (
    token.epoch === logicConnectionEpoch &&
    token.seq === logicReadSeq[token.cap]
  );
}

/**
 * Publish one read's result atomically: the data slot and the health
 * outcome change together and subscribers see exactly one consistent
 * snapshot. A stale token (superseded by a newer read or a reconnect)
 * publishes nothing — in particular a late success never clears a
 * recent failure. Returns whether the publication was accepted.
 */
export function publishLogicRead(
  cap: LogicReadCapability,
  token: LogicReadToken,
  action: LogicReadDataAction,
  outcome: LogicReadOutcome | null,
): boolean {
  // TASK-511: a token minted for one capability never publishes
  // another's slot — `isCurrentLogicRead` only validates the token
  // against its OWN capability lane, so the cross-capability check
  // must be explicit here.
  if (token.cap !== cap) return false;
  if (!isCurrentLogicRead(token)) return false;
  let dataChanged = false;
  if (action.kind === "set") {
    if (logicReadData[cap] !== action.value) {
      logicReadData[cap] = action.value;
      dataChanged = true;
    }
  } else if (action.kind === "clear") {
    if (cap in logicReadData) {
      delete logicReadData[cap];
      dataChanged = true;
    }
  }
  if (dataChanged) delete logicReadObservationCache[cap];
  const outcomeChanged = applyLogicReadOutcome(cap, outcome);
  if (dataChanged && !outcomeChanged) notifyLogicObservationListeners();
  return true;
}

export interface JoinedLogicRead<T> {
  token: LogicReadToken;
  promise: Promise<T>;
}

/**
 * Single-flight per capability: concurrent readers join the one
 * in-flight load instead of issuing duplicate bridge reads. With
 * `force`, a new load starts (new token) and supersedes the in-flight
 * one — its late publication is rejected by `publishLogicRead`. Used
 * after mutations so a refresh never joins a pre-mutation read.
 */
export function joinLogicRead<T>(
  cap: LogicReadCapability,
  loader: () => Promise<T>,
  opts?: { force?: boolean },
): JoinedLogicRead<T> {
  const existing = logicReadInFlight[cap];
  if (existing && !opts?.force) {
    return {
      token: existing.token,
      promise: existing.promise as Promise<T>,
    };
  }
  const token = beginLogicRead(cap);
  const promise = loader();
  const entry = { token, promise: promise as Promise<unknown> };
  logicReadInFlight[cap] = entry;
  const clear = () => {
    if (logicReadInFlight[cap] === entry) delete logicReadInFlight[cap];
  };
  void promise.then(clear, clear);
  return { token, promise };
}

// TASK-511: activation intent lane, separate from read freshness.
// Opening a graph is a user navigation fact with its OWN monotonic
// identity; before this lane it minted a graph *read* token, so any
// ordinary refresh/poll that began while the open was in flight
// superseded the read token and the opened document's publication
// was silently rejected (the store kept the previous graph). Now:
// reads never mint into or invalidate this lane, and an accepted
// activation publication supersedes in-flight graph reads instead
// (their pre-activation tokens stop being current). A reconnect
// (`noteLogicCapability`) resets every read lane but deliberately
// RETAINS the pending intent: its dead-connection result cannot
// publish, yet the intent stays named (`getPendingLogicActivation`)
// until the consumer re-applies it once after recovery or abandons
// it explicitly — never applied twice, never dropped in silence.
export interface LogicActivationIntent {
  readonly intentId: number;
  readonly assetId: string;
  readonly epoch: number;
}

let logicActivationSeq = 0;
let pendingLogicActivation: LogicActivationIntent | null = null;

/** Mint a new activation intent, superseding any pending one. */
export function beginLogicActivation(assetId: string): LogicActivationIntent {
  const intent: LogicActivationIntent = {
    intentId: ++logicActivationSeq,
    assetId,
    epoch: logicConnectionEpoch,
  };
  pendingLogicActivation = intent;
  return intent;
}

/** The pending (not yet applied or abandoned) activation intent, if any. */
export function getPendingLogicActivation(): LogicActivationIntent | null {
  return pendingLogicActivation;
}

/** True only while `intent` is pending and minted in the current connection. */
export function isCurrentLogicActivation(
  intent: LogicActivationIntent,
): boolean {
  return (
    pendingLogicActivation?.intentId === intent.intentId &&
    intent.epoch === logicConnectionEpoch
  );
}

/**
 * Publish an opened graph as the active observation. Accepted only
 * for the latest pending intent in the current connection epoch:
 * superseded intents and dead-connection results publish nothing
 * (the intent stays pending across a reconnect until re-applied or
 * abandoned). On acceptance the intent is consumed (applied once)
 * and in-flight graph reads minted before this publication are
 * superseded, so a late read cannot overwrite the opened graph.
 */
export function publishLogicActivation(
  intent: LogicActivationIntent,
  value: unknown,
): boolean {
  if (pendingLogicActivation?.intentId !== intent.intentId) return false;
  if (intent.epoch !== logicConnectionEpoch) return false;
  logicReadSeq.graph += 1;
  pendingLogicActivation = null;
  if (logicReadData.graph !== value) {
    logicReadData.graph = value;
    delete logicReadObservationCache.graph;
  }
  const outcomeChanged = applyLogicReadOutcome("graph", null);
  if (!outcomeChanged) notifyLogicObservationListeners();
  return true;
}

/**
 * Explicitly abandon a pending intent (consumer gave up applying it).
 * Returns whether the intent was still pending.
 */
export function abandonLogicActivation(intent: LogicActivationIntent): boolean {
  if (pendingLogicActivation?.intentId !== intent.intentId) return false;
  pendingLogicActivation = null;
  return true;
}

/**
 * TASK-459 episode notice: runs once per module connection. An
 * incomplete module produces exactly one warning identifying the
 * logic capability as unavailable — never one per call (calls to
 * the absent bindings take the existing unavailable lane without
 * re-warning). Reconnecting/reloading the module re-runs this:
 * a complete module clears the episode, an incomplete one starts
 * a fresh episode with its single warning.
 */
export function noteLogicCapability(cap: LogicCapability): void {
  logicCapability = cap;
  // TASK-483: a new connection starts a fresh read-health episode —
  // runtime outcomes from the previous module never survive it, so
  // recovery after reconnect re-derives from detection alone and
  // repopulates from fresh reads, never from stale outcomes.
  // TASK-495: the epoch bump also invalidates every in-flight read
  // token and drops every published data slot, so consumers never see
  // the previous module's payload under the new connection's health.
  // TASK-511: the pending activation intent is NOT dropped here — it
  // is a user fact, not a read; it stays pending (unpublishable from
  // the dead connection) until re-applied after recovery or named
  // abandoned via `abandonLogicActivation`.
  logicConnectionEpoch += 1;
  logicReadInFlight = {};
  for (const capKey of Object.keys(logicReadData) as LogicReadCapability[]) {
    delete logicReadData[capKey];
  }
  for (const capKey of Object.keys(
    logicReadObservationCache,
  ) as LogicReadCapability[]) {
    delete logicReadObservationCache[capKey];
  }
  logicReadOutcomes = {};
  invalidateLogicReadHealth();
  notifyLogicObservationListeners();
  if (cap.available) {
    logicUnavailableNotified = false;
    return;
  }
  if (logicUnavailableNotified) return;
  logicUnavailableNotified = true;
  console.warn(
    `[bridge] Logic capability unavailable in loaded WASM module ` +
      `(missing export(s): ${cap.missing.join(", ")}); logic editing ` +
      `is disabled for this connection while scene editing remains ` +
      `operational. Reconnect or reload the module to recover.`,
  );
}

function refreshViews() {
  if (!wasm || !wasmMemory) return;
  const currentSize = wasmMemory.buffer.byteLength;
  if (currentSize !== lastMemSize) {
    lastMemSize = currentSize;
    cmdView = new DataView(
      wasmMemory.buffer,
      wasm.get_command_bus_ptr(),
      wasm.get_command_bus_len(),
    );
    evtView = new DataView(
      wasmMemory.buffer,
      wasm.get_event_bus_ptr(),
      wasm.get_event_bus_len(),
    );
  }
}

function pollEvents() {
  if (!evtView || !frameCallback) return;
  const writeOffset = evtView.getUint32(0, true);
  let pos = 8;
  while (pos + 4 <= writeOffset) {
    const type = evtView.getUint16(pos, true);
    const len = evtView.getUint16(pos + 2, true);
    if (pos + 4 + len > evtView.byteLength) break;
    const payload = new DataView(
      evtView.buffer,
      evtView.byteOffset + pos + 4,
      len,
    );
    frameCallback(type, payload);
    pos += 4 + len;
  }
  evtView.setUint32(0, 8, true);
}

// ─────────────────────────────────────────────────────────────────────────────
// Single-flight engine init (H0.05)
// ─────────────────────────────────────────────────────────────────────────────

/** Explicit init state machine — consumers await `engineReady()`, they do not
 * probe globals or poll for readiness. */
export type EngineInitState = "idle" | "initializing" | "ready" | "failed";

let engineInitState: EngineInitState = "idle";
let engineInitPromise: Promise<void> | null = null;

export function getEngineInitState(): EngineInitState {
  return engineInitState;
}

/** The explicit readiness contract: resolves once the engine, session and
 * bridges are usable. Rejects if init has not been started yet. */
export function engineReady(): Promise<void> {
  if (engineInitState === "ready") return Promise.resolve();
  if (engineInitPromise) return engineInitPromise;
  return Promise.reject(new Error("engine init has not started"));
}

/**
 * Test namespace (TASK-19 AC1): every test-only bridge operation lives on
 * `window.__editorTest__` and is registered ONLY in dev/test builds
 * (`import.meta.env.DEV`), so a production build never exposes privileged
 * test operations. Production readiness (`__bevyEngineStarted`) and the
 * Rust-consumed `window.opfs_*` / `window.onFrameEnd` externs deliberately
 * stay top-level: product code and Rust depend on them in production.
 */
interface EditorTestNamespace {
  /** Flipped by tests to clear the simulated-init-failure fault. */
  allowEngineInit: boolean;
  engineReady?: () => Promise<void>;
  engineInitState?: () => EngineInitState;
  /** TASK-443: measured boot phase durations (ms) of the current/last init. */
  bootPhaseMs?: () => Record<string, number>;
  /** TASK-459: logic capability detected in the loaded WASM module. */
  getLogicCapability?: () => LogicCapability;
  /** TASK-483: shared per-capability logic read health snapshot. */
  getLogicReadHealth?: () => LogicReadHealth;
  /** TASK-495: shared per-capability observation (data slot + health entry). */
  getLogicReadObservation?: (
    cap: LogicReadCapability,
  ) => LogicReadCapObservation;
  rehydrateProjectStore?: () => unknown;
  initProjectStore?: () => unknown;
  getEditorMode?: () => string;
  sendMoveSprite?: (x: number, y: number) => void;
  submitPluginChangeSet?: (
    extensionId: string,
    changeSetJson: string,
  ) => unknown;
}

function editorTestNamespace(): EditorTestNamespace | undefined {
  if (!import.meta.env.DEV) return undefined;
  const w = window as any;
  w.__editorTest__ ??= { allowEngineInit: false };
  return w.__editorTest__ as EditorTestNamespace;
}

export async function initEngine(
  canvasId: string,
  onEvent: (type: number, payload: DataView) => void,
): Promise<void> {
  // H0.05: observability hooks — installed up front so they exist even when
  // init fails or while it is in flight. `__bevyEngineStarted` remains as the
  // Playwright wait signal; product code must await `engineReady()` instead
  // of probing globals.
  const testNamespace = editorTestNamespace();
  if (testNamespace) {
    testNamespace.engineReady = () => engineReady();
    testNamespace.engineInitState = () => getEngineInitState();
  }

  // H0.05 AC#1: single-flight. Repeated calls (React remounts, double init,
  // test re-entry) join the in-flight or completed init instead of creating a
  // second session or registering half the components mid-hydration. A failed
  // init is retryable: the next call starts a fresh attempt.
  if (engineInitState === "initializing" && engineInitPromise) {
    return engineInitPromise;
  }
  if (engineInitState === "ready") {
    return;
  }

  const isRetry = engineInitState === "failed";
  engineInitState = "initializing";
  engineInitPromise = doInitEngine(canvasId, onEvent)
    .then(() => {
      engineInitState = "ready";
    })
    .catch((e) => {
      engineInitState = "failed";
      engineInitPromise = null;
      throw e;
    });
  return engineInitPromise;
}

async function doInitEngine(
  canvasId: string,
  onEvent: (type: number, payload: DataView) => void,
): Promise<void> {
  console.log("[bridge] Loading WASM module...");

  // TASK-443: per-phase boot timings. The big phases (WASM
  // instantiate/compile and the synchronous `start_engine`) run on
  // the main thread and cannot yield — wasm-bindgen's web target has
  // no async-instantiate escape hatch here and Bevy app construction
  // is synchronous Rust. Measuring them keeps that cost explicit
  // instead of promising an async boot; the shell signals the
  // not-ready window meanwhile (MenuBar engineReady).
  const bootPhaseStart = performance.now();
  const bootPhaseMs: Record<string, number> = {};
  let phaseT = bootPhaseStart;
  const phase = (name: string): void => {
    const now = performance.now();
    bootPhaseMs[name] = Math.round(now - phaseT);
    phaseT = now;
  };

  // Test hook (H0.05 AC#3 evidence): deterministic init failure so the retry
  // flow can be exercised end to end. Disabled by flipping the flag, which
  // the recovery spec does before pressing the retry affordance.
  if (
    import.meta.env.DEV &&
    new URLSearchParams(window.location.search).has("simulate-init-failure") &&
    (window as any).__editorTest__?.allowEngineInit !== true
  ) {
    throw new Error("Simulated engine init failure (H0.05 test hook)");
  }

  // The wasm-bindgen glue guards re-initialization (`wasm !== undefined`
  // returns the existing instance), so a retry after a failed attempt is
  // safe with the same statically analyzable import — which keeps the vite
  // production bundle working (a variable dynamic import would not bundle).
  const wasmModule = await import("./wasm/editor_application.js");
  await wasmModule.default();
  phase("wasmLoadInstantiate");
  wasm = wasmModule;
  console.log("[bridge] WASM module loaded");

  // TASK-459: detect the real logic capability of the module just
  // connected and open a fresh notice episode for this connection.
  // An incomplete module warns once here; reconnecting/reloading
  // the module re-runs detection and recovers when complete.
  logicUnavailableNotified = false;
  noteLogicCapability(detectLogicCapability(wasmModule));

  frameCallback = onEvent;

  // Expose OPFS bridge functions for wasm_bindgen externs.
  // (These MUST stay ahead of init_project_store — that function calls
  //  list_tree_op/read_op through this bridge to hydrate the in-memory
  //  mirror from OPFS. The other window.* test bridges are deferred to
  //  AFTER init_project_store to avoid racing the thread_local
  //  PROJECT_STORE. See the comment block below.)
  (window as any).opfs_save_file = opfsSaveFile;
  (window as any).opfs_load_file = opfsLoadFile;
  (window as any).opfs_list_files = opfsListFiles;
  (window as any).opfs_list_tree = opfsListTree;
  (window as any).opfs_exists = opfsExists;
  (window as any).opfs_delete_file = opfsDeleteFile;
  (window as any).opfs_save_binary = opfsSaveBinary;
  // TASK-52 test hook (dev only): deterministic hydrate read failure so the
  // essential/optional classification can be exercised end to end in the
  // browser. `?simulate-hydrate-read-failure=<opfs-path>` makes binary reads
  // of that path fail while the parameter is present (hydrate reads through
  // `opfs_load_binary`). Mirrors the `simulate-init-failure` hook above;
  // never active in production builds.
  const hydrateReadFailurePath = import.meta.env.DEV
    ? new URLSearchParams(window.location.search).get(
        "simulate-hydrate-read-failure",
      )
    : null;
  (window as any).opfs_load_binary = async (path: string) => {
    if (hydrateReadFailurePath && path === hydrateReadFailurePath) {
      return {
        ok: false,
        error: `Injected hydrate read failure for ${path} (TASK-52 test hook)`,
      };
    }
    return opfsLoadBinary(path);
  };
  // Atomic-write bridge (shadow + commit + cleanup). Installed before
  // init_project_store because hydrate may invoke it if a pre-existing
  // path happens to be touched (currently hydrate only deletes .tmp
  // shadows, but the symmetry keeps the contract uniform).
  registerBridgeBinding("opfs_save_atomic", opfsSaveAtomic);

  // Initialize the Rust-side project store: eagerly hydrates the OPFS mirror
  // through the window.opfs_* bridge installed above (ADR-0031 composition
  // root, single hydrate). Must run before any scene/persistence call.
  await wasm.init_project_store();
  phase("initProjectStore");
  console.log("[bridge] Project store hydrated");

  // TASK-19 AC1: test-only operations register on the dev/test namespace
  // only (`window.__editorTest__`); undefined in production builds.
  const testNamespace = editorTestNamespace();
  if (testNamespace) {
    testNamespace.bootPhaseMs = () => ({ ...bootPhaseMs });
    testNamespace.getLogicCapability = () => getLogicCapability();
    testNamespace.getLogicReadHealth = () => getLogicReadHealth();
    testNamespace.getLogicReadObservation = (cap) =>
      getLogicReadObservation(cap);
  }

  // ── Test bridge: expose WASM exports on window AFTER init_project_store.
  // These bridges are intentionally deferred until the project store is
  // hydrated. Otherwise concurrent callers (Playwright tests waiting on
  // `typeof window.__editorTest__.load_scene === "function"`) can race the thread_local
  // PROJECT_STORE registration (crates/editor-model/src/ports.rs) and hit
  // "project store not initialized" when calling load_scene / load_project
  // before the OPFS hydrate completes. The topbar visibility signal is
  // unreliable as a readiness check because React renders AppHeader
  // unconditionally; the only safe contract is: after initEngine resolves,
  // every registry bridge is callable. (Recovery-3, 2026-09-06; TASK-329:
  // specs now probe the DEV-gated `window.__editorTest__` mirror, product
  // code calls the registry through EditorGateway.)
  (window as any).onFrameEnd = () => {
    refreshViews();
    pollEvents();
  };

  // TASK-53: after a scene-mutating WASM call succeeds, notify
  // `useSceneState` so it refetches the snapshot immediately instead
  // of waiting for its degraded revision poll. Event name must match
  // `SCENE_CHANGED_EVENT` in services/EditorGateway.ts.
  const emitSceneChanged = (): void => {
    window.dispatchEvent(new Event("bevy-scene-changed"));
  };

  // TASK-509: emit the scene-changed invalidation only when an
  // attributed history envelope reports `applied` (a failed
  // envelope — empty history, never-ran refusal — changed no
  // document; the applied-but-unlanded case is already pending
  // custody, whose restore emits on landing).
  const emitOnAppliedOperation = (result: unknown): void => {
    try {
      const outcome =
        typeof result === "string"
          ? (JSON.parse(result) as { outcome?: unknown }).outcome
          : undefined;
      if (outcome === "applied") emitSceneChanged();
    } catch {
      // A malformed envelope emits nothing; the gateway's shape
      // validation reports it typed instead.
    }
  };

  // TASK-340: wrap a mutating wrapper's result so the scene-changed
  // event fires once the mutation actually succeeded (sync return or
  // resolved promise). This is the invalidation signal that replaced
  // sub-second polling of scene/log/catalog state in the frontend.
  const emitOnSuccess = <T>(result: T): T => {
    if (
      result !== null &&
      typeof result === "object" &&
      typeof (result as { then?: unknown }).then === "function"
    ) {
      return (result as unknown as Promise<unknown>).then((v) => {
        emitSceneChanged();
        return v;
      }) as T;
    }
    emitSceneChanged();
    return result;
  };

  // Expose load_scene_json for testing
  bridgeApi.load_scene_json = (json: string) => {
    const result = wasm.load_scene_json(json);
    emitSceneChanged();
    return result;
  };
  // Expose dispatch_command for testing (typed command system)
  bridgeApi.dispatch_command = (json: string) => {
    const result = wasm.dispatch_command(json);
    emitSceneChanged();
    return result;
  };
  // Expose undo/redo for testing (operation log)
  bridgeApi.undo = () => {
    const result = wasm.undo();
    emitSceneChanged();
    return result;
  };
  bridgeApi.redo = () => {
    const result = wasm.redo();
    emitSceneChanged();
    return result;
  };
  // TASK-509: attributed history operations. Registered only when
  // the loaded module exposes them (TASK-459 pattern): a stale
  // module leaves the bindings absent and the gateway takes the
  // legacy lane with an explicitly unknown revision. The scene-
  // changed invalidation fires only for an `applied` outcome —
  // a failed envelope changed no document (its diagnosis rides
  // the envelope itself, never a re-read).
  if (typeof wasm.undo_operation === "function") {
    bridgeApi.undo_operation = () => {
      const result = wasm.undo_operation();
      emitOnAppliedOperation(result);
      return result;
    };
  }
  if (typeof wasm.redo_operation === "function") {
    bridgeApi.redo_operation = () => {
      const result = wasm.redo_operation();
      emitOnAppliedOperation(result);
      return result;
    };
  }
  // TASK-505: pending-custody recovery (TASK-490 WASM exports
  // `get_pending_custody_status` / `restore_pending_detached_focus`).
  // Registered only when the loaded module actually exposes them
  // (TASK-459 pattern): a stale module leaves both bindings absent
  // and the gateway takes the export-unavailable lane instead of a
  // callable-looking TypeError. Restore never repeats the command
  // that produced the custodied focus — it only lands it.
  if (typeof wasm.get_pending_custody_status === "function") {
    bridgeApi.get_pending_custody_status = () =>
      wasm.get_pending_custody_status();
  }
  if (typeof wasm.restore_pending_detached_focus === "function") {
    bridgeApi.restore_pending_detached_focus = () => {
      const result = wasm.restore_pending_detached_focus();
      // Existing invalidation (`bevy-scene-changed`): only an
      // EFFECTIVE landing changes the document/history the preview
      // and observation must show. A clear (nothing pending) emits
      // nothing; a thrown still-pending never reaches this line.
      let custody: unknown;
      try {
        custody = (JSON.parse(result) as { custody?: unknown }).custody;
      } catch {
        custody = undefined;
      }
      if (custody === "restored") emitSceneChanged();
      return result;
    };
  }
  bridgeApi.get_log_state = () => wasm.get_log_state();
  // Expose OPFS persistence for testing
  bridgeApi.save_scene = (name: string) => emitOnSuccess(wasm.save_scene(name));
  bridgeApi.load_scene = (name: string) =>
    wasm.load_scene_by_name(name).then((result: unknown) => {
      emitSceneChanged();
      return result;
    });
  bridgeApi.list_scenes = () => wasm.list_scenes();
  bridgeApi.project_exists = () => wasm.project_exists();
  // Expose schema registry persistence for testing
  bridgeApi.save_schema = (typeId: string) => wasm.save_schema(typeId);
  bridgeApi.load_schema = (typeId: string) => wasm.load_schema(typeId);
  bridgeApi.delete_schema = (typeId: string) => wasm.delete_schema(typeId);
  bridgeApi.list_schemas = () => wasm.list_schemas();
  // TASK-810: canonical entity creation templates resolved in Rust
  // (composition + schema defaults). Registered only when the loaded
  // module exposes the export (TASK-459 pattern).
  if (typeof wasm.entity_create_templates === "function") {
    bridgeApi.entity_create_templates = () => wasm.entity_create_templates();
  }
  bridgeApi.register_schema = (json: string) =>
    wasm.register_schema_from_json(json);
  bridgeApi.unregister_schema = (typeId: string) =>
    wasm.unregister_schema(typeId);
  bridgeApi.is_builtin_type = (typeId: string) => wasm.is_builtin_type(typeId);
  bridgeApi.combined_registry_size = () => wasm.combined_registry_size();
  bridgeApi.get_combined_schemas_json = () => wasm.get_combined_schemas_json();
  bridgeApi.load_project = () => wasm.load_project();
  // TASK-148: product bridge (not test-only). The example-project
  // loader (services/sampleLoader) writes example files to OPFS
  // through the raw opfs_save_file bridge, which bypasses the engine
  // mirror that load_project reads; this re-reads OPFS into the
  // mirror so the example loads without a page reload. Idempotent.
  // The DEV-only __editorTest__.rehydrateProjectStore alias below
  // stays for existing test suites.
  bridgeApi.rehydrate_project_store = () => wasm.rehydrate_project_store();
  // Test-only bridge: re-hydrate the in-memory project-store mirror from
  // current OPFS state. Required after tests write raw OPFS via
  // `window.opfs_save_file` (bypassing the engine's mirror-write path)
  // and before calling `load_project`/etc. so the engine sees the
  // freshly-written files. See `editor-wasm/src/lib.rs:rehydrate_project_store`.
  if (testNamespace) {
    testNamespace.rehydrateProjectStore = () => wasm.rehydrate_project_store();
  }
  // Test-only bridge (TASK-12): call `init_project_store` directly again.
  // The Rust side is first-wins idempotent (published `AppContainer` only),
  // so a second call must resolve Ok without rebuilding session/store or
  // losing pending ChangeSets. Exposed only on the dev/test namespace
  // (`window.__editorTest__.initProjectStore`), never in production builds.
  if (testNamespace) {
    testNamespace.initProjectStore = () => wasm.init_project_store();
  }
  // Hito 7 — SceneComponent authoring (PR2): expose the
  // `bind_scene_to_schema`, `create_scene_component`, and
  // `list_scene_component_schemas` WASM exports so the schema authoring panel
  // and Playwright tests can drive the registry directly. They already exist
  // on the wasm module — only the bridge was missing (ADR-0018 §direct WASM
  // exports). No behavioural change for existing surfaces.
  bridgeApi.create_scene_component = (json: string) =>
    wasm.create_scene_component(json);
  bridgeApi.bind_scene_to_schema = (
    typeId: string,
    sceneAssetId: string | null,
  ) => wasm.bind_scene_to_schema(typeId, sceneAssetId ?? null);
  bridgeApi.list_scene_component_schemas = () =>
    wasm.list_scene_component_schemas();
  // Expose scene snapshot read for UI panels
  bridgeApi.get_scene_snapshot = () => wasm.get_scene_snapshot();
  bridgeApi.get_scene_revision = () => wasm.get_scene_revision();
  bridgeApi.get_document_revision = () => wasm.get_document_revision();
  // TASK-438: coherent snapshot+revision from one Rust read.
  bridgeApi.get_scene_observation = () => wasm.get_scene_observation();
  // Expose DynamicScene export (Hito 0 §9.5) for UI/tests
  bridgeApi.export_dynamic_scene_wasm = (json: string) =>
    wasm.export_dynamic_scene_wasm(json);
  // Expose Rust code export (PR2 — code-export)
  bridgeApi.export_code = (json: string) => wasm.export_code(json);

  // ── Scene Instance Placement (PR3) ────────────────────────────────────────
  bridgeApi.place_scene_instance = (
    assetId: string,
    translationJson?: string,
  ) => wasm.place_scene_instance(assetId, translationJson ?? null);
  bridgeApi.remove_scene_instance = (instanceId: string) =>
    wasm.remove_scene_instance(instanceId);
  bridgeApi.replace_scene_instance_asset = (
    instanceId: string,
    newAssetId: string,
  ) => wasm.replace_scene_instance_asset(instanceId, newAssetId);
  bridgeApi.get_scene_instances = () => wasm.get_scene_instances();
  bridgeApi.get_instance_components_wasm = (instanceId: string) =>
    wasm.get_instance_components_wasm(instanceId);

  // ── Override / Resync (override-resync-workbench) ──────────────────────────
  bridgeApi.validate_overrides_wasm = (
    instanceJson: string,
    assetJson: string,
  ) => wasm.validate_overrides_wasm(instanceJson, assetJson);
  bridgeApi.effective_values_wasm = (instanceJson: string, assetJson: string) =>
    wasm.effective_values_wasm(instanceJson, assetJson);
  bridgeApi.try_rebind_wasm = (orphanedPatchJson: string, assetJson: string) =>
    wasm.try_rebind_wasm(orphanedPatchJson, assetJson);
  bridgeApi.get_resync_reports = () => wasm.get_resync_reports();
  // ── Override Mutation (level-inspector-and-override-panel PR3) ────────────
  bridgeApi.override_field_status_wasm = (instanceJson: string) =>
    wasm.override_field_status_wasm(instanceJson);
  bridgeApi.upsert_override_wasm = (
    instanceId: string,
    localId: string,
    typeId: string,
    fieldPathJson: string,
    valueJson: string,
  ) =>
    wasm.upsert_override_wasm(
      instanceId,
      localId,
      typeId,
      fieldPathJson,
      valueJson,
    );
  bridgeApi.revert_override_wasm = (
    instanceId: string,
    localId: string,
    typeId: string,
    fieldPathJson: string,
  ) => wasm.revert_override_wasm(instanceId, localId, typeId, fieldPathJson);

  // ── Validation Center (validation-center) ──────────────────────────────────
  bridgeApi.get_validation_issues_wasm = () =>
    wasm.get_validation_issues_wasm();

  // ── Scene Instance Layer (scene-instance-layer) ──────────────────────────
  bridgeApi.list_scene_instance_layers_wasm = (assetJson: string) =>
    wasm.list_scene_instance_layers_wasm(assetJson);
  bridgeApi.create_scene_instance_layer_wasm = (
    assetJson: string,
    name: string,
    kind: string,
  ) => wasm.create_scene_instance_layer_wasm(assetJson, name, kind);
  bridgeApi.delete_scene_instance_layer_wasm = (
    assetJson: string,
    layerId: string,
  ) => wasm.delete_scene_instance_layer_wasm(assetJson, layerId);
  bridgeApi.set_asset_document_wasm = (assetJson: string) =>
    wasm.set_asset_document_wasm(assetJson);

  // ── Runtime Preview Inspector (runtime-preview-inspector) ────────────────
  bridgeApi.get_preview_metrics_wasm = () => wasm.get_preview_metrics_wasm();
  bridgeApi.get_preview_mapping_wasm = () => wasm.get_preview_mapping_wasm();
  bridgeApi.get_preview_provenance_wasm = (stableId: string) =>
    wasm.get_preview_provenance_wasm(stableId);
  // TASK-124: rebuild-cause + logic-activation exports. The
  // `useLogicActivation` hook polls the gateway bridge
  // (`get_rebuild_cause_wasm` / `get_logic_activation_events_wasm`);
  // without these assignments
  // both stayed `undefined` and `.rpi-rebuild-cause` never rendered.
  // `get_rebuild_cause_wasm` returns a plain JS object
  // `{ kind, ... }` (serde_wasm_bindgen of the internally-tagged
  // `RebuildCause` enum) or `null` when no rebuild has been recorded —
  // exactly the shape the hook consumes.
  bridgeApi.get_rebuild_cause_wasm = () => wasm.get_rebuild_cause_wasm();
  bridgeApi.get_logic_activation_events_wasm = () =>
    wasm.get_logic_activation_events_wasm();

  // ── Sprite2D image resolution diagnostics (TASK-57) ─────────────────────
  bridgeApi.get_sprite_image_diagnostics = () =>
    wasm.get_sprite_image_diagnostics();

  // ── Sprite2D material preset diagnostics (TASK-58) ──────────────────────
  bridgeApi.get_sprite_material_diagnostics = () =>
    wasm.get_sprite_material_diagnostics();
  // ── Animation clips over a regular atlas (TASK-59) ──────────────────────
  // Authoring writes go through the same direct-mutation bridge pattern as
  // paint_tile (scene document + mark_dirty in Rust); playback intents are
  // queued and drained by the preview playback system.
  bridgeApi.upsert_animation_clip = (clipJson: string) =>
    wasm.upsert_animation_clip(clipJson);
  bridgeApi.get_animation_clips = () => wasm.get_animation_clips();
  bridgeApi.delete_animation_clip = (clipName: string) =>
    wasm.delete_animation_clip(clipName);
  bridgeApi.rename_animation_clip = (oldName: string, newName: string) =>
    wasm.rename_animation_clip(oldName, newName);
  bridgeApi.set_sprite_animation_clip = (
    entityId: string,
    clipName: string,
    autoPlay: boolean,
  ) => wasm.set_sprite_animation_clip(entityId, clipName, autoPlay);
  bridgeApi.start_animation_clip = (entityId: string) =>
    wasm.start_animation_clip(entityId);
  bridgeApi.stop_animation_clip = (entityId: string) =>
    wasm.stop_animation_clip(entityId);
  bridgeApi.seek_animation_clip = (entityId: string, elapsedMs: number) =>
    wasm.seek_animation_clip(entityId, elapsedMs);
  bridgeApi.pause_animation_clip = (entityId: string) =>
    wasm.pause_animation_clip(entityId);
  bridgeApi.resume_animation_clip = (entityId: string) =>
    wasm.resume_animation_clip(entityId);
  bridgeApi.get_animation_state = (entityId: string) =>
    wasm.get_animation_state(entityId);

  // ── Rigging & Animation Studio (TASK-218, C12; TASK-260 CAS) ──────────
  // Thin wrappers over the wasm_rig_studio exports. Mutations emit
  // bevy-scene-changed (the Rust document moved through the command
  // log); all FK/IK/weight/curve logic stays in Rust. Every mutation
  // forwards the caller's observed revision (`expectedRevision`:
  // "" = expect no rig yet, omitted/null = legacy unguarded) and the
  // snapshot opt-in (`includeSnapshot`, default false = delta reply
  // with revision/delta/fk only, no full `state`).
  bridgeApi.get_rig_studio = () => wasm.get_rig_studio();
  bridgeApi.rig_studio_fk = () => wasm.rig_studio_fk();
  bridgeApi.rig_studio_sample_clip = (tMs: number) =>
    wasm.rig_studio_sample_clip(tMs);
  // TASK-761: typed animation-tracks projection of the active
  // clip (read-only; the tracks window fetches it once per
  // clip/state change, never per playback frame).
  bridgeApi.rig_studio_animation_tracks = () =>
    wasm.rig_studio_animation_tracks();
  bridgeApi.rig_studio_create_template = (
    kindSlug: string,
    size: number,
    expectedRevision?: string | null,
    includeSnapshot?: boolean,
  ) => {
    const result = wasm.rig_studio_create_template(
      kindSlug,
      size,
      expectedRevision ?? null,
      includeSnapshot ?? false,
    );
    emitSceneChanged();
    return result;
  };
  bridgeApi.rig_studio_set_rotation = (
    bone: string,
    rotationRad: number,
    snapRad: number,
    expectedRevision?: string | null,
    includeSnapshot?: boolean,
  ) => {
    const result = wasm.rig_studio_set_rotation(
      bone,
      rotationRad,
      snapRad,
      expectedRevision ?? null,
      includeSnapshot ?? false,
    );
    emitSceneChanged();
    return result;
  };
  bridgeApi.rig_studio_set_translation = (
    bone: string,
    x: number,
    y: number,
    snapUnits: number,
    expectedRevision?: string | null,
    includeSnapshot?: boolean,
  ) => {
    const result = wasm.rig_studio_set_translation(
      bone,
      x,
      y,
      snapUnits,
      expectedRevision ?? null,
      includeSnapshot ?? false,
    );
    emitSceneChanged();
    return result;
  };
  bridgeApi.rig_studio_set_ik_target = (
    x: number,
    y: number,
    expectedRevision?: string | null,
    includeSnapshot?: boolean,
  ) => {
    const result = wasm.rig_studio_set_ik_target(
      x,
      y,
      expectedRevision ?? null,
      includeSnapshot ?? false,
    );
    emitSceneChanged();
    return result;
  };
  bridgeApi.rig_studio_set_vertex_weight = (
    vertex: number,
    bone: string,
    weight: number,
    expectedRevision?: string | null,
    includeSnapshot?: boolean,
  ) => {
    const result = wasm.rig_studio_set_vertex_weight(
      vertex,
      bone,
      weight,
      expectedRevision ?? null,
      includeSnapshot ?? false,
    );
    emitSceneChanged();
    return result;
  };
  bridgeApi.rig_studio_set_active_skin = (
    skin: string,
    expectedRevision?: string | null,
    includeSnapshot?: boolean,
  ) => {
    const result = wasm.rig_studio_set_active_skin(
      skin,
      expectedRevision ?? null,
      includeSnapshot ?? false,
    );
    emitSceneChanged();
    return result;
  };
  bridgeApi.rig_studio_generate_walk = (
    clipName: string,
    expectedRevision?: string | null,
    includeSnapshot?: boolean,
  ) => {
    const result = wasm.rig_studio_generate_walk(
      clipName,
      expectedRevision ?? null,
      includeSnapshot ?? false,
    );
    emitSceneChanged();
    return result;
  };
  bridgeApi.rig_studio_set_active_clip = (
    clipName: string,
    expectedRevision?: string | null,
    includeSnapshot?: boolean,
  ) => {
    const result = wasm.rig_studio_set_active_clip(
      clipName,
      expectedRevision ?? null,
      includeSnapshot ?? false,
    );
    emitSceneChanged();
    return result;
  };
  bridgeApi.rig_studio_edit_key = (
    clipName: string,
    bone: string,
    keyIndex: number,
    rotationRad: number,
    expectedRevision?: string | null,
    includeSnapshot?: boolean,
  ) => {
    const result = wasm.rig_studio_edit_key(
      clipName,
      bone,
      keyIndex,
      rotationRad,
      expectedRevision ?? null,
      includeSnapshot ?? false,
    );
    emitSceneChanged();
    return result;
  };
  // TASK-824 (E4-01): scale/rest pose surface, per-effector IK
  // with bend inversion and a read-only reachability preview,
  // plus translation/scale clip-key edits. Same CAS contract
  // as above; the preview mutates nothing, so it never emits.
  bridgeApi.rig_studio_set_scale = (
    bone: string,
    x: number,
    y: number,
    snapUnits: number,
    expectedRevision?: string | null,
    includeSnapshot?: boolean,
  ) => {
    const result = wasm.rig_studio_set_scale(
      bone,
      x,
      y,
      snapUnits,
      expectedRevision ?? null,
      includeSnapshot ?? false,
    );
    emitSceneChanged();
    return result;
  };
  bridgeApi.rig_studio_set_rest = (
    bone: string,
    tx: number,
    ty: number,
    rotationRad: number,
    sx: number,
    sy: number,
    pivotX: number,
    pivotY: number,
    expectedRevision?: string | null,
    includeSnapshot?: boolean,
  ) => {
    const result = wasm.rig_studio_set_rest(
      bone,
      tx,
      ty,
      rotationRad,
      sx,
      sy,
      pivotX,
      pivotY,
      expectedRevision ?? null,
      includeSnapshot ?? false,
    );
    emitSceneChanged();
    return result;
  };
  bridgeApi.rig_studio_clear_bone_pose = (
    bone: string,
    expectedRevision?: string | null,
    includeSnapshot?: boolean,
  ) => {
    const result = wasm.rig_studio_clear_bone_pose(
      bone,
      expectedRevision ?? null,
      includeSnapshot ?? false,
    );
    emitSceneChanged();
    return result;
  };
  bridgeApi.rig_studio_set_ik_goal_target = (
    effector: string,
    x: number,
    y: number,
    expectedRevision?: string | null,
    includeSnapshot?: boolean,
  ) => {
    const result = wasm.rig_studio_set_ik_goal_target(
      effector,
      x,
      y,
      expectedRevision ?? null,
      includeSnapshot ?? false,
    );
    emitSceneChanged();
    return result;
  };
  bridgeApi.rig_studio_invert_ik_bend = (
    effector: string,
    expectedRevision?: string | null,
    includeSnapshot?: boolean,
  ) => {
    const result = wasm.rig_studio_invert_ik_bend(
      effector,
      expectedRevision ?? null,
      includeSnapshot ?? false,
    );
    emitSceneChanged();
    return result;
  };
  bridgeApi.rig_studio_preview_ik_target = (
    effector: string,
    x: number,
    y: number,
  ) => wasm.rig_studio_preview_ik_target(effector, x, y);
  bridgeApi.rig_studio_edit_translation_key = (
    clipName: string,
    bone: string,
    keyIndex: number,
    x: number,
    y: number,
    expectedRevision?: string | null,
    includeSnapshot?: boolean,
  ) => {
    const result = wasm.rig_studio_edit_translation_key(
      clipName,
      bone,
      keyIndex,
      x,
      y,
      expectedRevision ?? null,
      includeSnapshot ?? false,
    );
    emitSceneChanged();
    return result;
  };
  bridgeApi.rig_studio_edit_scale_key = (
    clipName: string,
    bone: string,
    keyIndex: number,
    x: number,
    y: number,
    expectedRevision?: string | null,
    includeSnapshot?: boolean,
  ) => {
    const result = wasm.rig_studio_edit_scale_key(
      clipName,
      bone,
      keyIndex,
      x,
      y,
      expectedRevision ?? null,
      includeSnapshot ?? false,
    );
    emitSceneChanged();
    return result;
  };
  bridgeApi.rig_studio_template_defaults = (kindSlug: string) =>
    wasm.rig_studio_template_defaults(kindSlug);
  // TASK-351 instance surface (rig.add_instance / rig.select_instance /
  // rig.set_instance_bone_rotation): same CAS + snapshot contract as
  // the bone/clip mutations above.
  bridgeApi.rig_studio_add_instance = (
    definitionId: string,
    instanceId: string,
    expectedRevision?: string | null,
    includeSnapshot?: boolean,
  ) => {
    const result = wasm.rig_studio_add_instance(
      definitionId,
      instanceId,
      expectedRevision ?? null,
      includeSnapshot ?? false,
    );
    emitSceneChanged();
    return result;
  };
  bridgeApi.rig_studio_select_instance = (
    instanceId: string,
    expectedRevision?: string | null,
    includeSnapshot?: boolean,
  ) => {
    const result = wasm.rig_studio_select_instance(
      instanceId,
      expectedRevision ?? null,
      includeSnapshot ?? false,
    );
    emitSceneChanged();
    return result;
  };
  // TASK-785: generate one high-level character recipe (the exact
  // recipe the gallery preview executed) into the active
  // document's rig; same CAS + snapshot contract as above.
  bridgeApi.rig_studio_instantiate_character = (
    recipeJson: string,
    expectedRevision?: string | null,
    includeSnapshot?: boolean,
  ) => {
    const result = wasm.rig_studio_instantiate_character(
      recipeJson,
      expectedRevision ?? null,
      includeSnapshot ?? false,
    );
    emitSceneChanged();
    return result;
  };
  bridgeApi.rig_studio_set_instance_bone_rotation = (
    instanceId: string,
    bone: string,
    rotationRad: number,
    snapRad: number,
    expectedRevision?: string | null,
    includeSnapshot?: boolean,
  ) => {
    const result = wasm.rig_studio_set_instance_bone_rotation(
      instanceId,
      bone,
      rotationRad,
      snapRad,
      expectedRevision ?? null,
      includeSnapshot ?? false,
    );
    emitSceneChanged();
    return result;
  };

  // ── Atlas Studio (TASK-220, C14) ─────────────────────────────────────
  // Thin wrappers over the wasm_atlas_studio exports. Mutations emit
  // bevy-scene-changed (the Rust document moved through the command
  // log); all packing logic stays in Rust.
  bridgeApi.get_atlas_studio = () => wasm.get_atlas_studio();
  bridgeApi.atlas_studio_add_source = (
    id: string,
    width: number,
    height: number,
  ) => {
    const result = wasm.atlas_studio_add_source(id, width, height);
    emitSceneChanged();
    return result;
  };
  // TASK-765: select a Sprite Studio frame by reference + revision and
  // upsert its provenance source into the atlas plan (plan only; host
  // writes crop/sheet files).
  bridgeApi.atlas_studio_add_sprite_frame = (
    frame: number,
    expectedSpriteRevision?: string | null,
  ) => {
    const result = wasm.atlas_studio_add_sprite_frame(
      frame,
      expectedSpriteRevision ?? null,
    );
    emitSceneChanged();
    return result;
  };
  bridgeApi.atlas_studio_remove_source = (id: string) => {
    const result = wasm.atlas_studio_remove_source(id);
    emitSceneChanged();
    return result;
  };
  bridgeApi.atlas_studio_set_options = (
    algorithmSlug: string,
    rotationSlug: string,
    padding: number,
    extrude: number,
    maxWidth: number,
    maxHeight: number,
    powerOfTwo: boolean,
  ) => {
    const result = wasm.atlas_studio_set_options(
      algorithmSlug,
      rotationSlug,
      padding,
      extrude,
      maxWidth,
      maxHeight,
      powerOfTwo,
    );
    emitSceneChanged();
    return result;
  };
  bridgeApi.atlas_studio_set_texture_set = (
    mapsCsv: string,
    variantsCsv: string,
  ) => {
    const result = wasm.atlas_studio_set_texture_set(mapsCsv, variantsCsv);
    emitSceneChanged();
    return result;
  };
  bridgeApi.atlas_studio_clear_texture_set = () => {
    const result = wasm.atlas_studio_clear_texture_set();
    emitSceneChanged();
    return result;
  };
  bridgeApi.atlas_studio_repack = () => {
    const result = wasm.atlas_studio_repack();
    emitSceneChanged();
    return result;
  };
  // TASK-821 (E2-02): guarded repack preview (pure, no scene
  // change) and confirm (publishes atlas state via the undoable
  // command and remaps clip frame rects by piece identity).
  bridgeApi.atlas_studio_repack_preview = (
    sourcesJson: string,
    optionsJson: string,
  ) => wasm.atlas_studio_repack_preview(sourcesJson, optionsJson);
  bridgeApi.atlas_studio_repack_confirm = (
    sourcesJson: string,
    optionsJson: string,
    expectedClipRevision: string,
  ) => {
    const result = wasm.atlas_studio_repack_confirm(
      sourcesJson,
      optionsJson,
      expectedClipRevision,
    );
    emitSceneChanged();
    return result;
  };
  bridgeApi.atlas_studio_clear = () => {
    const result = wasm.atlas_studio_clear();
    emitSceneChanged();
    return result;
  };

  // ── Sprite Studio (TASK-222, C16) ────────────────────────────────────
  // Thin wrappers over the wasm_sprite_studio exports. Mutations emit
  // bevy-scene-changed (the Rust document moved through the command
  // log); all pixel logic stays in Rust.
  bridgeApi.get_sprite_studio = () => wasm.get_sprite_studio();
  bridgeApi.sprite_studio_create = (
    width: number,
    height: number,
    fps: number,
  ) => {
    const result = wasm.sprite_studio_create(width, height, fps);
    emitSceneChanged();
    return result;
  };
  bridgeApi.sprite_studio_paint = (
    frame: number,
    layer: number,
    x: number,
    y: number,
    r: number,
    g: number,
    b: number,
    a: number,
    brushSize: number,
    brushShape: string,
    mirrorH: boolean,
    mirrorV: boolean,
  ) => {
    const result = wasm.sprite_studio_paint(
      frame,
      layer,
      x,
      y,
      r,
      g,
      b,
      a,
      brushSize,
      brushShape,
      mirrorH,
      mirrorV,
    );
    emitSceneChanged();
    return result;
  };
  bridgeApi.sprite_studio_erase = (
    frame: number,
    layer: number,
    x: number,
    y: number,
    brushSize: number,
    brushShape: string,
    mirrorH: boolean,
    mirrorV: boolean,
  ) => {
    const result = wasm.sprite_studio_erase(
      frame,
      layer,
      x,
      y,
      brushSize,
      brushShape,
      mirrorH,
      mirrorV,
    );
    emitSceneChanged();
    return result;
  };
  bridgeApi.sprite_studio_fill = (
    frame: number,
    layer: number,
    x: number,
    y: number,
    r: number,
    g: number,
    b: number,
    a: number,
    tolerance: number,
  ) => {
    const result = wasm.sprite_studio_fill(
      frame,
      layer,
      x,
      y,
      r,
      g,
      b,
      a,
      tolerance,
    );
    emitSceneChanged();
    return result;
  };
  bridgeApi.sprite_studio_add_frame = (durationMs: number) => {
    const result = wasm.sprite_studio_add_frame(durationMs);
    emitSceneChanged();
    return result;
  };
  bridgeApi.sprite_studio_add_layer = (frame: number, name: string) => {
    const result = wasm.sprite_studio_add_layer(frame, name);
    emitSceneChanged();
    return result;
  };
  bridgeApi.sprite_studio_set_layer_visible = (
    frame: number,
    layer: number,
    visible: boolean,
  ) => {
    const result = wasm.sprite_studio_set_layer_visible(frame, layer, visible);
    emitSceneChanged();
    return result;
  };
  bridgeApi.sprite_studio_set_layer_opacity = (
    frame: number,
    layer: number,
    opacity: number,
  ) => {
    const result = wasm.sprite_studio_set_layer_opacity(frame, layer, opacity);
    emitSceneChanged();
    return result;
  };
  bridgeApi.sprite_studio_set_frame_duration = (
    frame: number,
    durationMs: number,
  ) => {
    const result = wasm.sprite_studio_set_frame_duration(frame, durationMs);
    emitSceneChanged();
    return result;
  };
  bridgeApi.sprite_studio_flip_frame = (frame: number, vertical: boolean) => {
    const result = wasm.sprite_studio_flip_frame(frame, vertical);
    emitSceneChanged();
    return result;
  };
  bridgeApi.sprite_studio_clear = () => {
    const result = wasm.sprite_studio_clear();
    emitSceneChanged();
    return result;
  };
  bridgeApi.sprite_studio_flatten = (frame: number) =>
    wasm.sprite_studio_flatten(frame);
  // TASK-820: buffered stroke preview (read-only, no scene-changed)
  // and commit (one undoable operation), plus layer duplicate/move.
  bridgeApi.sprite_studio_stroke_preview = (
    frame: number,
    layer: number,
    erase: boolean,
    r: number,
    g: number,
    b: number,
    a: number,
    brushSize: number,
    brushShape: string,
    mirrorH: boolean,
    mirrorV: boolean,
    cells: string,
  ) =>
    wasm.sprite_studio_stroke_preview(
      frame,
      layer,
      erase,
      r,
      g,
      b,
      a,
      brushSize,
      brushShape,
      mirrorH,
      mirrorV,
      cells,
    );
  bridgeApi.sprite_studio_stroke_commit = (
    frame: number,
    layer: number,
    erase: boolean,
    r: number,
    g: number,
    b: number,
    a: number,
    brushSize: number,
    brushShape: string,
    mirrorH: boolean,
    mirrorV: boolean,
    cells: string,
  ) => {
    const result = wasm.sprite_studio_stroke_commit(
      frame,
      layer,
      erase,
      r,
      g,
      b,
      a,
      brushSize,
      brushShape,
      mirrorH,
      mirrorV,
      cells,
    );
    emitSceneChanged();
    return result;
  };
  bridgeApi.sprite_studio_duplicate_layer = (frame: number, layer: number) => {
    const result = wasm.sprite_studio_duplicate_layer(frame, layer);
    emitSceneChanged();
    return result;
  };
  bridgeApi.sprite_studio_move_layer = (
    frame: number,
    from: number,
    to: number,
  ) => {
    const result = wasm.sprite_studio_move_layer(frame, from, to);
    emitSceneChanged();
    return result;
  };

  // ── Sound Studio (TASK-776) ─────────────────────────────────────────────
  // Thin wrappers over the wasm_audio_studio exports. Every render,
  // fingerprint, preview transition and test-pickup decision lives in
  // Rust; the panel only forwards preset/seed/envelope edits and host
  // output availability.
  bridgeApi.audio_studio_get = () => wasm.audio_studio_get();
  bridgeApi.audio_studio_set_preset = (preset: string) =>
    wasm.audio_studio_set_preset(preset);
  bridgeApi.audio_studio_set_seed = (seed: number) =>
    wasm.audio_studio_set_seed(BigInt(Math.max(0, Math.trunc(seed))));
  bridgeApi.audio_studio_set_envelope = (
    attackMs: number,
    decayMs: number,
    sustainLevel: number,
    releaseMs: number,
  ) =>
    wasm.audio_studio_set_envelope(attackMs, decayMs, sustainLevel, releaseMs);
  bridgeApi.audio_studio_set_output = (deviceAvailable: boolean) =>
    wasm.audio_studio_set_output(deviceAvailable);
  bridgeApi.audio_studio_play = (deviceAvailable: boolean) =>
    wasm.audio_studio_play(deviceAvailable);
  bridgeApi.audio_studio_stop = () => wasm.audio_studio_stop();
  bridgeApi.audio_studio_tick = () => wasm.audio_studio_tick();
  bridgeApi.audio_studio_test_pickup = (
    deviceAvailable: boolean,
    eventId: string,
  ) => wasm.audio_studio_test_pickup(deviceAvailable, eventId);
  bridgeApi.audio_studio_restart = () => wasm.audio_studio_restart();
  bridgeApi.audio_studio_export = () => wasm.audio_studio_export();

  // ── Screen-flow studio (TASK-778) ─────────────────────────────────────
  // Thin wrappers over the wasm_screen_flow exports. Draft editing,
  // validation (broken-link origin), the save gate and the preview
  // stack all decide in Rust (screen_flow + screen_flow_session);
  // the panel only forwards graph selection, transition fields and
  // preview keys.
  bridgeApi.screen_flow_get = () => wasm.screen_flow_get();
  bridgeApi.screen_flow_select = (screenId: string) =>
    wasm.screen_flow_select(screenId);
  bridgeApi.screen_flow_set_transition = (
    from: string,
    event: string,
    to: string,
    kind: string,
  ) => wasm.screen_flow_set_transition(from, event, to, kind);
  bridgeApi.screen_flow_save = () => wasm.screen_flow_save();
  bridgeApi.screen_flow_reopen = () => wasm.screen_flow_reopen();
  bridgeApi.screen_flow_preview = (event: string) =>
    wasm.screen_flow_preview(event);

  // ── Colisiones Studio (TASK-772) ──────────────────────────────────────
  // Thin wrappers over the wasm_physics_studio exports. Every geometry
  // decision (trace, bake, vertex move, overlay) lives in Rust; the panel
  // only forwards the sprite alpha, bake tolerance and dragged vertices
  // in model y-up units. Mutations emit bevy-scene-changed (the Rust
  // document moved through the command log, one operation per drag).
  bridgeApi.get_physics_studio = () => wasm.get_physics_studio();
  bridgeApi.physics_studio_entities = () => wasm.physics_studio_entities();
  bridgeApi.physics_studio_trace = (
    ownerEntity: string,
    alphaJson: string,
    simplifyTolerance: number | null,
    decomposeConvex: boolean,
  ) => {
    const result = wasm.physics_studio_trace(
      ownerEntity,
      alphaJson,
      simplifyTolerance,
      decomposeConvex,
    );
    emitSceneChanged();
    return result;
  };
  bridgeApi.physics_studio_move_vertex = (
    collider: string,
    contour: number,
    vertex: number,
    x: number,
    y: number,
  ) => {
    const result = wasm.physics_studio_move_vertex(
      collider,
      Math.trunc(contour),
      Math.trunc(vertex),
      x,
      y,
    );
    emitSceneChanged();
    return result;
  };
  bridgeApi.physics_studio_overlay = (
    collider: string,
    simplifyTolerance: number | null,
  ) => wasm.physics_studio_overlay(collider, simplifyTolerance);

  // ── Illumination Studio (TASK-774) ───────────────────────────────────────
  // Read-mostly wrappers over wasm_illumination: maps are generated
  // in Rust by the shared service; the test light and the relief
  // draft never commit to the document, so no scene-changed event.
  bridgeApi.get_illumination_studio = (frame: number) =>
    wasm.get_illumination_studio(frame);
  bridgeApi.illumination_preview = (
    frame: number,
    heightsJson: string,
    lightX: number,
    lightY: number,
  ) => wasm.illumination_preview(frame, heightsJson, lightX, lightY);
  bridgeApi.illumination_paint_height = (
    width: number,
    height: number,
    heightsJson: string,
    x: number,
    y: number,
    radius: number,
    strength: number,
    kind: string,
  ) =>
    wasm.illumination_paint_height(
      width,
      height,
      heightsJson,
      x,
      y,
      radius,
      strength,
      kind,
    );
  bridgeApi.illumination_destinations = () => wasm.illumination_destinations();
  bridgeApi.illumination_apply = (destinationId: string) =>
    wasm.illumination_apply(destinationId);
  // ── HUD Localization window (TASK-777) ────────────────────────────────
  // Thin wrappers over the wasm_localization_hud exports. Every catalog
  // decision (key tree, parallel resolve + fallback, placeholder gaps,
  // pseudolocalized HUD layout, batch import/export, revision-guarded
  // writes) lives in Rust (`LocalizationService`); the panel only
  // forwards search/selection/params and renders. The session is not
  // document state, so no scene-changed signal is emitted. A missing
  // WASM export answers the structured unavailable error instead of
  // throwing (TASK-459 registered-means-callable pattern).
  const localizationHudCall =
    (name: string) =>
    (...args: unknown[]) => {
      const fn = wasm?.[name];
      if (typeof fn !== "function") {
        return JSON.stringify({
          ok: false,
          error: {
            code: "bridge_unavailable",
            message: `localization HUD bridge export ${name} unavailable`,
          },
        });
      }
      return fn(...args);
    };
  registerBridgeBinding(
    "localization_hud_get",
    localizationHudCall("localization_hud_get"),
  );
  registerBridgeBinding(
    "localization_hud_set_translation",
    (key: string, locale: string, text: string, expectedRevision: number) =>
      localizationHudCall("localization_hud_set_translation")(
        key,
        locale,
        text,
        BigInt(Math.max(0, Math.trunc(expectedRevision))),
      ),
  );
  registerBridgeBinding(
    "localization_hud_export",
    localizationHudCall("localization_hud_export"),
  );
  registerBridgeBinding(
    "localization_hud_import",
    (text: string, format: string, expectedRevision: number) =>
      localizationHudCall("localization_hud_import")(
        text,
        format,
        BigInt(Math.max(0, Math.trunc(expectedRevision))),
      ),
  );

  // ── Play/Stop Mode (build-and-run-loop) ──────────────────────────────────
  bridgeApi.enter_play_mode = () => wasm.enter_play_mode();
  bridgeApi.exit_play_mode = () => wasm.exit_play_mode();
  // TASK-788: per-tick Play inspection + queued pause/step + discard.
  bridgeApi.set_play_paused_wasm = (paused: boolean) =>
    wasm.set_play_paused_wasm(paused);
  bridgeApi.request_play_step_wasm = () => wasm.request_play_step_wasm();
  bridgeApi.get_play_tick_inspection_wasm = () =>
    wasm.get_play_tick_inspection_wasm();
  bridgeApi.get_runtime_deltas_wasm = () => wasm.get_runtime_deltas_wasm();
  bridgeApi.discard_runtime_deltas_wasm = () =>
    wasm.discard_runtime_deltas_wasm();

  // ── BSN file export (bsn-file-export-research) ────────────────────────────
  bridgeApi.export_asset_to_bsn_wasm = (assetId: string) =>
    wasm.export_asset_to_bsn_wasm(assetId);

  // ── BSN file import (bsn-file-import) ───────────────────────────────────
  bridgeApi.import_bsn_text_to_asset_wasm = (bsnText: string) =>
    wasm.import_bsn_text_to_asset_wasm(bsnText);

  bridgeApi.import_bsn_asset_wasm = (name: string, bsnText: string) =>
    wasm.import_bsn_asset_wasm(name, bsnText);

  // ── Tile Painting (level-design-tools PR2) ────────────────────────────────
  // TASK-768: layer creation on the same AssetCommand surface as
  // paint_tile/erase_tile (mirrors public asset.create_tile_layer).
  bridgeApi.create_tile_layer = (
    assetRef: string,
    layerId: string,
    name: string,
    tilesetId: string,
    gridWidth: number,
    gridHeight: number,
  ) =>
    wasm.create_tile_layer(
      assetRef,
      layerId,
      name,
      tilesetId,
      gridWidth,
      gridHeight,
    );
  bridgeApi.paint_tile = (
    assetRef: string,
    layerId: string,
    x: number,
    y: number,
    tilesetId: string,
    localIndex: number,
  ) => wasm.paint_tile(assetRef, layerId, x, y, tilesetId, localIndex);
  bridgeApi.erase_tile = (
    assetRef: string,
    layerId: string,
    x: number,
    y: number,
  ) => wasm.erase_tile(assetRef, layerId, x, y);

  // ── TASK-796 guarded graphic-session level lane ───────────────────────────
  // JSON-envelope exports over the same AssetCommand/Rust domain the Map
  // studio and CLI/MCP run. Every read/mutation returns an envelope string
  // (session identity + revision CAS enforced in Rust); the GUI emits
  // bevy-scene-changed only when a mutation envelope reports ok:true.
  const emitOnEnvelope = (result: string): string => {
    try {
      if ((JSON.parse(result) as { ok?: unknown }).ok === true) {
        emitSceneChanged();
      }
    } catch {
      // Malformed envelope: no invalidation signal; the adapter reports
      // the typed malformed_result failure.
    }
    return result;
  };
  bridgeApi.get_level_studio = () => wasm.get_level_studio();
  bridgeApi.level_studio_open_target = (logicalPath: string) =>
    wasm.level_studio_open_target(logicalPath);
  bridgeApi.level_studio_create_tile_layer = (
    assetRef: string,
    layerId: string,
    name: string,
    tilesetId: string,
    gridWidth?: number | null,
    gridHeight?: number | null,
    expectedRevision?: string | null,
    includeSnapshot?: boolean,
  ) =>
    emitOnEnvelope(
      wasm.level_studio_create_tile_layer(
        assetRef,
        layerId,
        name,
        tilesetId,
        gridWidth ?? null,
        gridHeight ?? null,
        expectedRevision ?? null,
        includeSnapshot ?? false,
      ),
    );
  bridgeApi.level_studio_paint_tile = (
    assetRef: string,
    layerId: string,
    x: number,
    y: number,
    tilesetId: string,
    localIndex: number,
    expectedRevision?: string | null,
    includeSnapshot?: boolean,
  ) =>
    emitOnEnvelope(
      wasm.level_studio_paint_tile(
        assetRef,
        layerId,
        x,
        y,
        tilesetId,
        localIndex,
        expectedRevision ?? null,
        includeSnapshot ?? false,
      ),
    );
  bridgeApi.level_studio_erase_tile = (
    assetRef: string,
    layerId: string,
    x: number,
    y: number,
    expectedRevision?: string | null,
    includeSnapshot?: boolean,
  ) =>
    emitOnEnvelope(
      wasm.level_studio_erase_tile(
        assetRef,
        layerId,
        x,
        y,
        expectedRevision ?? null,
        includeSnapshot ?? false,
      ),
    );

  // ── TASK-795 guarded graphic-session animation lane ──────────────────────
  // JSON-envelope exports over the same model clip operations the
  // Inspector Animation section and CLI/MCP run. Every read/mutation
  // returns an envelope string (session identity + revision CAS
  // enforced in Rust); the GUI emits bevy-scene-changed only when a
  // mutation envelope reports ok:true.
  bridgeApi.get_anim_studio = () => wasm.get_anim_studio();
  bridgeApi.anim_studio_upsert_clip = (
    clipJson: string,
    expectedSceneId?: string | null,
    expectedRevision?: string | null,
    includeSnapshot?: boolean,
  ) =>
    emitOnEnvelope(
      wasm.anim_studio_upsert_clip(
        clipJson,
        expectedSceneId ?? null,
        expectedRevision ?? null,
        includeSnapshot ?? false,
      ),
    );
  bridgeApi.anim_studio_marker_add = (
    clipName: string,
    markerName: string,
    elapsedMs: number,
    expectedSceneId?: string | null,
    expectedRevision?: string | null,
    includeSnapshot?: boolean,
  ) =>
    emitOnEnvelope(
      wasm.anim_studio_marker_add(
        clipName,
        markerName,
        elapsedMs,
        expectedSceneId ?? null,
        expectedRevision ?? null,
        includeSnapshot ?? false,
      ),
    );
  bridgeApi.anim_studio_assign = (
    entityId: string,
    clipName: string,
    autoPlay: boolean,
    expectedSceneId?: string | null,
    expectedRevision?: string | null,
    includeSnapshot?: boolean,
  ) =>
    emitOnEnvelope(
      wasm.anim_studio_assign(
        entityId,
        clipName,
        autoPlay,
        expectedSceneId ?? null,
        expectedRevision ?? null,
        includeSnapshot ?? false,
      ),
    );

  // ── TASK-797 guarded graphic-session logic lane ───────────────────────────
  // JSON-envelope exports over the same logic domain the Logic Graph
  // editor and CLI/MCP run (model apply, validation registry,
  // editor.LogicBinding projection). Reads/mutations return envelope
  // strings (graph + scene session identity and revision CAS enforced
  // in Rust); the GUI emits bevy-scene-changed only when a mutation
  // envelope reports ok:true. logic.open resolves its target through
  // logic_studio_open_target and focuses it through the existing
  // open_logic_graph_asset OPFS/GUI open binding below.
  const emitOnLogicEnvelope = (result: string): string => {
    try {
      if ((JSON.parse(result) as { ok?: unknown }).ok === true) {
        emitSceneChanged();
      }
    } catch {
      // Malformed envelope: no invalidation signal; the adapter reports
      // the typed malformed_result failure.
    }
    return result;
  };
  bridgeApi.get_logic_studio = () => wasm.get_logic_studio();
  bridgeApi.logic_studio_open_target = (logicalPath: string) =>
    wasm.logic_studio_open_target(logicalPath);
  bridgeApi.logic_studio_apply_command = (
    logicalPath: string,
    commandJson: string,
    expectedRevision?: string | null,
    includeSnapshot?: boolean,
  ) =>
    emitOnLogicEnvelope(
      wasm.logic_studio_apply_command(
        logicalPath,
        commandJson,
        expectedRevision ?? null,
        includeSnapshot ?? false,
      ),
    );
  bridgeApi.logic_studio_validate = (logicalPath: string) =>
    wasm.logic_studio_validate(logicalPath);
  bridgeApi.logic_studio_bind = (
    entityId: string,
    logicalPath: string,
    expectedSceneId?: string | null,
    expectedRevision?: string | null,
    includeSnapshot?: boolean,
  ) =>
    emitOnLogicEnvelope(
      wasm.logic_studio_bind(
        entityId,
        logicalPath,
        expectedSceneId ?? null,
        expectedRevision ?? null,
        includeSnapshot ?? false,
      ),
    );
  bridgeApi.logic_studio_tick = (entityId: string, heldKeysJson: string) =>
    wasm.logic_studio_tick(entityId, heldKeysJson);

  // ── Tileset CRUD (level-design-tools PR1) ────────────────────────────────
  bridgeApi.list_tilesets = () => wasm.list_tilesets();
  bridgeApi.load_tileset = (id: string) => wasm.load_tileset(id);
  bridgeApi.save_tileset = (tilesetJson: string) =>
    wasm.save_tileset(tilesetJson);
  bridgeApi.delete_tileset = (id: string) => wasm.delete_tileset(id);

  // ── Scene Registry (PR2 multi-scene) ──────────────────────────────────────
  // TASK-340: registry mutations emit bevy-scene-changed on success so
  // useScenes/useSceneState/useLogState refresh by event, not polling.
  bridgeApi.scene_create = (name: string) =>
    emitOnSuccess(wasm.scene_create(name));
  // TASK-539: explicit-copy create (dialog opt-in only).
  bridgeApi.scene_create_copy = (name: string) =>
    emitOnSuccess(wasm.scene_create_copy(name));
  bridgeApi.scene_switch = (id: string) => emitOnSuccess(wasm.scene_switch(id));
  bridgeApi.scene_switch_commit = (id: string) =>
    emitOnSuccess(wasm.scene_switch_commit(id));
  // TASK-138: real Discard (revert to saved baseline, then switch).
  // TASK-458: discard-in-place (`discard_scene_changes`, no switch)
  // for the single-scene dirty guard.
  // TASK-697 (R26 b06): both bindings register ONLY when the loaded
  // module exports them — no `scene_switch_commit` fallback, which
  // would persist the dirty focus (the opposite of Discard). A
  // missing binding stays absent and `services/scenes.ts` throws
  // the typed `DiscardExportUnavailableError` before any mutation.
  for (const [name, binding] of Object.entries(
    createDiscardBridgeBindings(wasm, emitOnSuccess),
  )) {
    registerBridgeBinding(name, binding);
  }
  bridgeApi.scene_delete = (id: string) => emitOnSuccess(wasm.scene_delete(id));
  bridgeApi.scene_rename = (id: string, newName: string) =>
    emitOnSuccess(wasm.scene_rename(id, newName));
  bridgeApi.list_scenes_extended = () => wasm.list_scenes_extended();
  bridgeApi.get_current_scene_id = () => wasm.get_current_scene_id();

  // ── AutoLayer + entity listing (TASK-80) ─────────────────────────────────
  // These six WASM exports existed in crates/editor-bevy (wasm_auto_layer.rs
  // and lib.rs `list_scene_entities`) and the GUI already called them through
  // EditorGateway, but this bridge never assigned them to window — every
  // AutoLayerPanel operation failed with "export not available", the stale
  // banner never appeared, and entity search silently returned nothing.
  // Direct delegation, same pattern as the sibling bridges above: no return
  // conversion (the stale check resolves to a JS boolean and
  // list_scene_entities to a JS array, which is what callers expect).
  // list_scene_entities returns JsValue built from serde_json::Value
  // objects, which serde-wasm-bindgen materialises as JS `Map`s — the
  // consumer (useGlobalSearch) reads plain-object fields (`name`, …),
  // so normalise Maps to plain objects here. Non-Map entries (and
  // non-array results) pass through unchanged.
  bridgeApi.list_scene_entities = (sceneId: string) => {
    const raw = wasm.list_scene_entities(sceneId);
    if (Array.isArray(raw)) {
      return raw.map((entry: unknown) =>
        entry instanceof Map ? Object.fromEntries(entry.entries()) : entry,
      );
    }
    return raw;
  };
  bridgeApi.is_auto_layer_stale_wasm = (assetRef: string, layerId: string) =>
    wasm.is_auto_layer_stale_wasm(assetRef, layerId);
  bridgeApi.regenerate_auto_layer_wasm = (assetRef: string, layerId: string) =>
    wasm.regenerate_auto_layer_wasm(assetRef, layerId);
  // TASK-769: read-only preview + revision-checked apply, same pattern.
  bridgeApi.preview_auto_layer_wasm = (assetRef: string, layerId: string) =>
    wasm.preview_auto_layer_wasm(assetRef, layerId);
  bridgeApi.regenerate_auto_layer_checked_wasm = (
    assetRef: string,
    layerId: string,
    expectedSourceGeneration: number,
  ) =>
    // u64 wasm-bindgen parameters arrive as BigInt (audio_studio_set_seed precedent).
    wasm.regenerate_auto_layer_checked_wasm(
      assetRef,
      layerId,
      BigInt(Math.max(0, Math.trunc(expectedSourceGeneration))),
    );
  bridgeApi.add_auto_rule_wasm = (
    assetRef: string,
    layerId: string,
    ruleJson: string,
  ) => wasm.add_auto_rule_wasm(assetRef, layerId, ruleJson);
  bridgeApi.update_auto_rule_wasm = (
    assetRef: string,
    layerId: string,
    ruleIndex: number,
    ruleJson: string,
  ) => wasm.update_auto_rule_wasm(assetRef, layerId, ruleIndex, ruleJson);
  bridgeApi.remove_auto_rule_wasm = (
    assetRef: string,
    layerId: string,
    ruleIndex: number,
  ) => wasm.remove_auto_rule_wasm(assetRef, layerId, ruleIndex);

  // ── Test bridges ─────────────────────────────────────────────────────────
  // Reader for editorMode — P5 of app-characterization.spec.ts asserts the
  // composition-root boundary by reading this getter (dev/test namespace:
  // `window.__editorTest__.getEditorMode`). Writer side lives in
  // useEditorWorkspaceController.bindTestHooks (which mutates React state
  // and notifies the shared editorModeBridge module).
  if (testNamespace) {
    testNamespace.getEditorMode = (): string => getEditorMode();
  }

  // ── Source File CRUD (PR2 code-editor-foundation) ───────────────────────────
  bridgeApi.list_source_files = () => wasm.list_source_files();
  bridgeApi.read_source_file = (id: string) => wasm.read_source_file(id);
  bridgeApi.write_source_file = (id: string, content: string) =>
    wasm.write_source_file(id, content);
  bridgeApi.create_source_file = (path: string, name: string) =>
    wasm.create_source_file(path, name);
  bridgeApi.delete_source_file = (id: string) => wasm.delete_source_file(id);

  // ── Rust Source Integration (rust-source-integration) ───────────────────────
  bridgeApi.find_source_location = (typeId: string) =>
    wasm.find_source_location(typeId);

  // ── Asset Pipeline — binary OPFS texture assets ─────────────────────────────
  bridgeApi.list_asset_files = () => wasm.list_asset_files();
  bridgeApi.import_asset_file = (
    name: string,
    mimeType: string,
    bytes: Uint8Array,
  ) => wasm.import_asset_file(name, mimeType, bytes);
  bridgeApi.read_asset_file_bytes = (id: string) =>
    wasm.read_asset_file_bytes(id);
  bridgeApi.delete_asset_file = (id: string) => wasm.delete_asset_file(id);
  // ── Texture profiles (TASK-63): sidecar metadata, sampler-only effect ────
  bridgeApi.get_texture_profile = (id: string) => wasm.get_texture_profile(id);
  bridgeApi.set_texture_profile = (
    id: string,
    profile: string,
    derived: string,
  ) => wasm.set_texture_profile(id, profile, derived);
  bridgeApi.get_texture_profile_diagnostics = () =>
    wasm.get_texture_profile_diagnostics();

  // ── Scene Asset Browser + Authoring (PR3) ──────────────────────────────────
  bridgeApi.create_scene_asset = (name: string, role: string) =>
    wasm.create_scene_asset(name, role);
  bridgeApi.rename_scene_asset = (assetId: string, newPath: string) =>
    wasm.rename_scene_asset(assetId, newPath);
  bridgeApi.duplicate_scene_asset = (assetId: string) =>
    wasm.duplicate_scene_asset(assetId);
  bridgeApi.delete_scene_asset = (assetId: string) =>
    wasm.delete_scene_asset(assetId);
  bridgeApi.list_scene_assets = (roleFilter?: string) =>
    wasm.list_scene_assets(roleFilter ?? null);
  bridgeApi.open_scene_asset = (assetId: string) =>
    wasm.open_scene_asset(assetId);
  // TASK-782: read-only resource definition read-model (never mutates the
  // focused asset slot nor the scene).
  bridgeApi.scene_asset_definition_wasm = (assetRef: string) =>
    wasm.scene_asset_definition_wasm(assetRef);
  // TASK-771: reproducible region regeneration review over the level
  // asset's saved world manifest. Preview never mutates the document;
  // save/adopt persist the focused asset through the Rust core.
  bridgeApi.world_studio_save_manifest = (
    assetRef: string,
    paramsJson: string,
  ) => wasm.world_studio_save_manifest(assetRef, paramsJson);
  bridgeApi.world_studio_preview_region = (
    assetRef: string,
    candidateParamsJson: string,
    regionJson: string,
  ) =>
    wasm.world_studio_preview_region(assetRef, candidateParamsJson, regionJson);
  bridgeApi.world_studio_adopt_region = (
    assetRef: string,
    candidateParamsJson: string,
    previewJson: string,
  ) =>
    wasm.world_studio_adopt_region(assetRef, candidateParamsJson, previewJson);
  bridgeApi.close_scene_asset = () => wasm.close_scene_asset();
  bridgeApi.get_asset_document_json = () => wasm.get_asset_document_json();
  bridgeApi.get_scene_asset_catalog_json = () =>
    wasm.get_scene_asset_catalog_json();
  bridgeApi.dispatch_asset_command = (cmdJson: string) =>
    wasm.dispatch_asset_command(cmdJson);
  bridgeApi.undo_asset = () => wasm.undo_asset();
  bridgeApi.redo_asset = () => wasm.redo_asset();
  bridgeApi.get_asset_log_state = () => wasm.get_asset_log_state();
  bridgeApi.save_scene_asset = () => emitOnSuccess(wasm.save_scene_asset());

  // ── Logic Graph Authoring (logic-graph-authoring-ui) ────────────────────────
  // TASK-459: a wrapper is registered only when its interior export
  // exists in the loaded module (see `detectLogicCapability` above).
  // An absent interior export leaves the binding absent, so callers
  // take the capability-unavailable lane instead of a `TypeError`
  // from calling `undefined` behind a function-typed exterior.
  const logicWrappers: Record<string, (...args: never[]) => unknown> = {
    dispatch_logic_command: (cmdJson: string) =>
      wasm.dispatch_logic_command(cmdJson),
    undo_logic: () => wasm.undo_logic(),
    redo_logic: () => wasm.redo_logic(),
    get_logic_log_state: () => wasm.get_logic_log_state(),
    get_logic_graph: () => wasm.get_logic_graph(),
    create_logic_graph_asset: (assetId: string, logicalPath: string) =>
      wasm.create_logic_graph_asset(assetId, logicalPath),
    open_logic_graph_asset: (assetId: string) =>
      wasm.open_logic_graph_asset(assetId),
    list_logic_graph_assets: () => wasm.list_logic_graph_assets(),
    get_logic_graph_catalog_revision: () =>
      wasm.get_logic_graph_catalog_revision(),
    get_node_descriptors: () => wasm.get_node_descriptors(),
    // Direct in-memory graph registration (TASK-60): the evaluator
    // registry half of graph loading, without the OPFS catalog
    // round-trip.
    register_logic_graph_wasm: (
      assetId: string,
      version: number,
      graphJson: string,
    ) => wasm.register_logic_graph_wasm(assetId, version, graphJson),
  };
  for (const [name, wrapper] of Object.entries(logicWrappers)) {
    if (typeof (wasm as Record<string, unknown>)[name] === "function") {
      bridgeApi[name] = wrapper;
    }
  }

  // sendMoveSprite (LinearBus raw command, used by legacy tests) is a
  // test-only operation: dev/test namespace only (TASK-19 AC1).
  if (testNamespace) testNamespace.sendMoveSprite = sendMoveSprite;

  // Step 1: Create buses BEFORE starting engine
  wasm.create_buses();
  console.log("[bridge] Buses created");

  // Step 2: Set up DataView references to shared memory
  refreshViews();
  // TASK-87 (F2): the raw bus ptr/len values are internal diagnostic noise
  // for a new user, so they only print on explicit opt-in during local
  // development (?debug-bridge=1 on a dev build) — never on a clean boot.
  if (
    import.meta.env.DEV &&
    new URLSearchParams(window.location.search).has("debug-bridge")
  ) {
    console.log(
      `[bridge] cmdView: ptr=${wasm.get_command_bus_ptr()} len=${wasm.get_command_bus_len()}`,
    );
    console.log(
      `[bridge] evtView: ptr=${wasm.get_event_bus_ptr()} len=${wasm.get_event_bus_len()}`,
    );
  }

  // Step 3: Start Bevy engine. We start it synchronously so the readiness
  // signal below is only published AFTER start_engine returned without
  // throwing. The previous setTimeout(0) indirection caused `isEngineReady()`
  // to report true before start_engine had a chance to wire its linear-memory
  // views, which is the root cause of the WASM env init flakes Playwright
  // surfaces. We split the publish step so hooks/tests that check
  // window.__bevyEngineStarted see the engine only after it has really
  // started its first frame.
  console.log("[bridge] Starting Bevy engine...");
  phaseT = performance.now();
  wasm.start_engine(canvasId);
  // TASK-443: measured sync block (Bevy app construction on the main
  // thread). This duration is inherent to the synchronous wasm-bindgen
  // boot path; it is reported, not hidden behind an async promise.
  phase("startEngineSync");
  console.log("[bridge] Bevy engine started");

  // TASK-357: restore the persisted project on boot. `save_scene`
  // durably writes `scenes/<name>.scene.json` + `project.json` to
  // OPFS, but nothing re-read them at startup: a reload booted an
  // empty registry (Assets ▸ Scenes 0) over a fresh Default Scene,
  // so saved work looked lost. Loading here — before the readiness
  // flag publishes — makes the first snapshot the restored scene.
  // A missing project (first run) is the normal no-op; a corrupt
  // one is logged and boot continues with the default scene.
  try {
    if (await wasm.project_exists()) {
      await wasm.load_project();
      // `load_project` ends with `replace_active_doc`, which
      // re-points the registry current at the doc's internal
      // `scene_id` ("default" for a doc saved from the initial
      // scene) instead of its persisted name — leaving no scene
      // tab active and name-based save paths blind. Land
      // deliberately on the persisted active scene.
      const projectResult = await opfsLoadFile("project.json");
      if (projectResult.ok && projectResult.value) {
        const project = JSON.parse(projectResult.value) as {
          active_scene?: string | null;
          scenes?: string[];
        };
        const target = project.active_scene ?? project.scenes?.[0];
        const current = await wasm.get_current_scene_id();
        if (target && current !== target) {
          await wasm.scene_switch_commit(target);
        }
      }
      console.log("[bridge] Persisted project restored from OPFS");
    }
  } catch (e) {
    console.error("[bridge] Failed to restore persisted project:", e);
  }
  phase("restoreProject");
  bootPhaseMs.total = Math.round(performance.now() - bootPhaseStart);
  console.log(`[bridge] boot phases ${JSON.stringify(bootPhaseMs)}`);

  (window as any).__bevyEngineStarted = true;
  bridgeApi.__bevyEngineStarted = true;

  // Step 4: Wire up hot-reload event bus → Rust WASM
  unsubSource = subscribeHotReload("hot-reload-source", (event) => {
    if (event.type === "hot-reload-source") {
      callBridgeLocal("hot_reload_source_wasm", event.fileId);
    }
  });
  unsubAsset = subscribeHotReload("hot-reload-asset", (event) => {
    if (event.type === "hot-reload-asset") {
      callBridgeLocal("hot_reload_asset_wasm", event.assetId);
    }
  });

  // Expose for direct invocation from Playwright / external integrations
  bridgeApi.hot_reload_source_wasm = (fileId: string) =>
    wasm.hot_reload_source_wasm(fileId);
  bridgeApi.hot_reload_asset_wasm = (assetId: string) =>
    wasm.hot_reload_asset_wasm(assetId);
  bridgeApi.force_reload_wasm = () => wasm.force_reload_wasm();

  // ── ChangeWorkbench WASM exports (ADR-0039) ───────────────────────────────
  bridgeApi.submit_pending_change_set = (json: string) =>
    wasm.submit_pending_change_set(json);
  bridgeApi.get_pending_change_sets = () => wasm.get_pending_change_sets();
  bridgeApi.get_pending_change_set_ops = (id: string) =>
    wasm.get_pending_change_set_ops(id);
  bridgeApi.preview_pending_change_set = (id: string) =>
    wasm.preview_pending_change_set(id);
  bridgeApi.approve_change_set = (id: string) => wasm.approve_change_set(id);
  bridgeApi.approve_selected_ops = (id: string, indicesJson: string) =>
    wasm.approve_selected_ops(id, indicesJson);
  bridgeApi.reject_change_set = (id: string) => wasm.reject_change_set(id);
  bridgeApi.get_change_set_summaries = () => wasm.get_change_set_summaries();

  // ── Playground workspace (TASK-269 graphic lane) ─────────────────────
  bridgeApi.playground_run_graphic = (json: string) =>
    wasm.playground_run_graphic(json);
  bridgeApi.playground_snapshot_graphic = () =>
    wasm.playground_snapshot_graphic();
  bridgeApi.scene_playground_run = (json: string) =>
    wasm.scene_playground_run(json);
  bridgeApi.scene_playground_snapshot = () => wasm.scene_playground_snapshot();
  // ── Generator discovery (TASK-368 graphic seam) ────────────────────
  bridgeApi.playground_generators_list = () =>
    wasm.playground_generators_list();
  bridgeApi.playground_generators_describe = (id: string) =>
    wasm.playground_generators_describe(id);
  // ── Replay verify/inspect/diagnose (TASK-369 browser bridge) ───────
  bridgeApi.playground_playtest_verify = (
    replayJson: string,
    windowRadius?: number | null,
  ) => wasm.playground_playtest_verify(replayJson, windowRadius ?? null);
  bridgeApi.playground_playtest_contrast = (
    replayJson: string,
    windowRadius?: number | null,
  ) => wasm.playground_playtest_contrast(replayJson, windowRadius ?? null);
  bridgeApi.playground_playtest_inspect = (
    replayJson: string,
    centerTick?: number | null,
    radius?: number | null,
  ) =>
    wasm.playground_playtest_inspect(
      replayJson,
      centerTick ?? null,
      radius ?? null,
    );
  bridgeApi.playground_playtest_diagnose = (
    replayJson: string,
    entityId?: string | null,
  ) => wasm.playground_playtest_diagnose(replayJson, entityId ?? null);
  // ── Composition gallery (TASK-370 read lane) ─────────────────────
  bridgeApi.scene_gallery_list = (payloadJson: string, queryJson: string) =>
    wasm.scene_gallery_list(payloadJson, queryJson);
  bridgeApi.scene_gallery_describe = (payloadJson: string, id: string) =>
    wasm.scene_gallery_describe(payloadJson, id);
  bridgeApi.scene_gallery_preview = (
    payloadJson: string,
    id: string,
    requestJson: string,
  ) => wasm.scene_gallery_preview(payloadJson, id, requestJson);

  // ── Extension ChangeSet submission (ADR-0040) ────────────────────────────
  // TASK-303: the bridge no longer accepts a caller-declared extension id.
  // The host issues an opaque session token bound to the registration; the
  // test hook mints one for the (host-seeded, registered) extension and
  // presents the token — identity is resolved host-side from the token.
  if (testNamespace) {
    testNamespace.submitPluginChangeSet = (
      extensionId: string,
      changeSetJson: string,
    ) =>
      wasm.submit_plugin_change_set_wasm(
        // Typed export appears with the next wasm-pack regen of the glue.
        (wasm as any).mint_extension_session_wasm(extensionId),
        changeSetJson,
      );
  }

  // ── World Workspace WASM exports (ADR-0037) ───────────────────────────────
  bridgeApi.create_world_wasm = (name: string) => wasm.create_world_wasm(name);
  bridgeApi.save_world_wasm = () => wasm.save_world_wasm();
  bridgeApi.load_world_wasm = (name: string) => wasm.load_world_wasm(name);
  bridgeApi.list_worlds_wasm = () => wasm.list_worlds_wasm();
  bridgeApi.delete_world_wasm = (worldId: string) =>
    wasm.delete_world_wasm(worldId);
  bridgeApi.validate_world_topology_wasm = (worldId: string) =>
    wasm.validate_world_topology_wasm(worldId);
  bridgeApi.place_level_in_world_wasm = (
    levelId: string,
    x: number,
    y: number,
  ) => wasm.place_level_in_world_wasm(levelId, x, y);
  bridgeApi.add_level_to_world_wasm = (
    levelId: string,
    assetRef: string,
    x: number,
    y: number,
  ) => wasm.add_level_to_world_wasm(levelId, assetRef, x, y);
  bridgeApi.connect_levels_wasm = (
    from: string,
    to: string,
    direction: string,
    kind: string,
  ) => wasm.connect_levels_wasm(from, to, direction, kind);
  bridgeApi.remove_link_wasm = (linkId: string) =>
    wasm.remove_link_wasm(linkId);
  bridgeApi.set_layout_policy_wasm = (policyJson: string) =>
    wasm.set_layout_policy_wasm(policyJson);
  bridgeApi.open_level_from_world_wasm = (levelId: string) =>
    wasm.open_level_from_world_wasm(levelId);

  // ── External Source Importers WASM exports (ADR-0041 / v0.93) ─────────────
  bridgeApi.list_importers_wasm = (kind?: string) =>
    wasm.list_importers_wasm(kind);
  bridgeApi.register_importer_wasm = (json: string) =>
    wasm.register_importer_wasm(json);
  bridgeApi.import_external_source_wasm = (
    kind: string,
    sourceUri: string,
    bytesB64: string,
    targetResourceRef: string,
  ) =>
    wasm.import_external_source_wasm(
      kind,
      sourceUri,
      bytesB64,
      targetResourceRef,
    );
  bridgeApi.reimport_external_source_wasm = (assetId: string) =>
    wasm.reimport_external_source_wasm(assetId);
  bridgeApi.get_external_source_wasm = (assetId: string) =>
    wasm.get_external_source_wasm(assetId);

  // TASK-329: dev/test specs reach the bridge through the DEV-gated
  // `window.__editorTest__` namespace only. Accessors delegate to the
  // internal registry so a spec wrapping `__editorTest__.<name>` patches
  // the exact binding the app calls through the gateway.
  if (testNamespace) {
    for (const key of Object.keys(bridgeApi)) {
      Object.defineProperty(testNamespace, key, {
        enumerable: true,
        configurable: true,
        get: () => bridgeApi[key],
        set: (v: unknown) => {
          bridgeApi[key] = v;
        },
      });
    }
  }

  console.log("[bridge] initEngine resolved");
}

export function sendMoveSprite(x: number, y: number) {
  if (!cmdView) {
    console.warn("[bridge] cmdView not ready");
    return;
  }
  refreshViews();
  const writeOffset = cmdView.getUint32(0, true);
  if (writeOffset + 12 > cmdView.byteLength) {
    console.warn("[bridge] Command bus full");
    return;
  }
  cmdView.setUint16(writeOffset, CMD_MOVE_SPRITE, true);
  cmdView.setUint16(writeOffset + 2, 8, true);
  cmdView.setFloat32(writeOffset + 4, x, true);
  cmdView.setFloat32(writeOffset + 8, y, true);
  cmdView.setUint32(0, writeOffset + 12, true);
}

/**
 * Dispatch a typed Command to the editor core.
 * @param envelope The CommandEnvelope (command + metadata) as JSON string.
 * @returns JSON string with CommandResult (inverse + snapshot).
 */
export async function dispatchCommand(envelope: object): Promise<string> {
  const json = JSON.stringify(envelope);
  return callBridgeLocal<string>("dispatch_command", json);
}

/**
 * Undo the last command. Returns the new document snapshot as JSON string.
 */
export async function undo(): Promise<string> {
  return callBridgeLocal<string>("undo");
}

/**
 * Redo the next command. Returns the new document snapshot as JSON string.
 */
export async function redo(): Promise<string> {
  return callBridgeLocal<string>("redo");
}

/**
 * Pending detached-custody status (TASK-505, TASK-490 core export):
 * `{ custody: "clear" }` or the pending origin identity
 * (`origin_path` / `scene_id` / `revision`) WITHOUT taking the
 * custodied focus. Consumers distinguish pending vs restored
 * custody from this typed result, never by parsing error text.
 */
export type PendingCustodyStatus =
  | { custody: "clear" }
  | {
      custody: "pending";
      origin_path: string | null;
      scene_id: string | null;
      revision: number;
    };

export async function getPendingCustodyStatus(): Promise<PendingCustodyStatus> {
  const raw = callBridgeLocal<string>("get_pending_custody_status");
  const parsed = JSON.parse(raw) as PendingCustodyStatus;
  if (parsed?.custody !== "clear" && parsed?.custody !== "pending") {
    throw new Error(
      "get_pending_custody_status returned an unknown custody state",
    );
  }
  return parsed;
}

/**
 * Restore a pending detached custody (TASK-505): lands the
 * custodied document + history in their origin slot WITHOUT
 * repeating the command/undo/redo that produced them. Returns
 * `{ custody: "restored" }` for an effective landing or
 * `{ custody: "clear" }` when nothing was pending. A refused
 * restore throws (custody retained) — retry the restore later,
 * never repeat the operation.
 */
export async function restorePendingCustody(): Promise<{
  custody: "restored" | "clear";
}> {
  const raw = callBridgeLocal<string>("restore_pending_detached_focus");
  const parsed = JSON.parse(raw) as { custody?: unknown };
  if (parsed?.custody !== "restored" && parsed?.custody !== "clear") {
    throw new Error(
      "restore_pending_detached_focus returned an unknown custody outcome",
    );
  }
  return parsed as { custody: "restored" | "clear" };
}

/**
 * Get operation log metadata (size, can_undo, can_redo, cursor).
 */
export async function getLogState(): Promise<{
  size: number;
  can_undo: boolean;
  can_redo: boolean;
  cursor: number;
  dirty: boolean;
}> {
  const json = callBridgeLocal<string>("get_log_state");
  const parsed = JSON.parse(json);
  // TASK-138: backend exposes `dirty` (saved-baseline truth). Fall
  // back to the legacy size predicate only for a stale WASM build.
  return { ...parsed, dirty: parsed.dirty ?? parsed.size > 0 };
}

/**
 * Get the current SceneDocument as a JS object, or null if no scene loaded.
 * Read-only — does NOT mutate state.
 */
export async function getSceneSnapshot(): Promise<any | null> {
  const snap = callBridgeLocal<unknown>("get_scene_snapshot");
  if (snap === null || snap === undefined) return null;
  if (typeof snap === "string") {
    return JSON.parse(snap);
  }
  return snap;
}

// TASK-732: the unused typed wrappers over the DynamicScene export and
// hot-reload WASM exports were retired after proving zero consumers. The
// backend bindings (`export_dynamic_scene_wasm`, `hot_reload_source_wasm`,
// `hot_reload_asset_wasm`) stay registered in bridgeApi and remain the
// compatibility contract: the hot-reload subscription invokes them directly
// and Playwright reaches them through the DEV `__editorTest__` mirror.
export function isEngineReady(): boolean {
  return (window as any).__bevyEngineStarted === true;
}

/**
 * Trigger a full reload: clear all caches and force a preview rebuild.
 */
export function forceReload(): void {
  callBridgeLocal("force_reload_wasm");
}

export { EVT_SPRITE_POSITION, EVT_FPS };
