/**
 * WebMCP browser adapter over the graphic session (TASK-180, evolved
 * by TASK-196 to catalog-derived tools).
 *
 * WebMCP is the experimental browser surface (`navigator.modelContext`,
 * on newer Chromium builds `document.modelContext`) that lets a page
 * register agent-callable tools directly. The registered tool set is
 * DERIVED from the TASK-187 capability passports — never hand-listed
 * here: `WEBMCP_CATALOG` (generated from the committed
 * `crates/editor-protocol/capabilities.json` golden by
 * `scripts/generate-webmcp-catalog.py`, mirroring the Rust
 * `derived_webmcp_tools`) carries one entry per passport whose
 * surfaces include WebMCP. This adapter supplies only the
 * graphic-session executors, keyed by tool name:
 *
 *   - Reads (`inspect`, `scene.get`, `entity.get`, `entity.list`,
 *     `component.schemas`, discovery) go through
 *     `EditorGateway.observeSceneSnapshot()` — ONE coherent
 *     snapshot+revision pair, never two separate reads that a
 *     concurrent mutation could split across revisions
 *     (TASK-498) — / the bridge schema list: the document the
 *     GUI shows.
 *   - Writes (entity/component authoring) go through
 *     `EditorGateway.dispatchCommand()`, the same dispatcher and
 *     Rust operation log the GUI uses, so a tool edit is visible
 *     immediately and undoable through the same history
 *     (`scene.undo` goes through the gateway's attributed
 *     `undoScene` — the operation's own snapshot/revision/log or
 *     its typed diagnosis, never a re-read afterwards, TASK-509).
 *   - Passports with no graphic-session dispatcher analogue carry
 *     no WebMcp surface and therefore derive no tool (declared in
 *     `surfaces_of`): native filesystem ops (`scene.create` /
 *     `scene.save` / `scene.list` / `scene.rename`), asset-bridge
 *     ops (`instance.*`, `asset.*`) and logic/animation bridge ops
 *     (`logic.*`, `anim.*`) stay on stdio MCP / Code Mode / CLI.
 *
 * Response and error shapes mirror `editor-mcp-server` (TASK-176):
 * success `{ ok: true, tool, ... }`, failure
 * `{ ok: false, tool, error: { code, message } }` with the same
 * semantic codes (`not_found`, `invalid_input`, `store_error`).
 * When the kernel/gateway supplied an explicit typed cause, the
 * error also carries `cause` with that code verbatim (TASK-498):
 * `code` stays the compatible public code and is never derived
 * from message text while an explicit code exists; a capability
 * gap (`export_not_available`) is a `store_error`, never blamed
 * on the caller as `invalid_input`. Mutations publish the
 * revision captured in their own `DispatchResult` (`null` =
 * explicitly unknown), never a token read back afterwards.
 * A mutation is accredited (`ok: true`) only after TASK-508
 * confirmation: the result form must validate
 * (`malformed_dispatch_result`) and the requested effect must be
 * verified in the result's own snapshot against the coherent
 * pre-dispatch observation (`effect_unconfirmed` /
 * `effect_indeterminate` / `effect_no_op` otherwise) — absence
 * of an error is never success by itself.
 * Responses are bounded (paginated entity pages, never whole-scene
 * dumps). Each tool's passport `required_permission` / `effect` /
 * `contract` ride along in `discover` / `describe` /
 * `capabilities.list` payloads; execution itself requires the open
 * local session (the WebMCP surface holds no external-write
 * passports by construction).
 *
 * Registration lifecycle (probed on real Chromium 151, TASK-196):
 * `modelContext.registerTool(tool, { signal })` returns a promise
 * and aborting the signal unregisters the tool; duplicate names
 * throw. `register()` hands one `AbortController` per tool,
 * `dispose()` aborts them all (plus any `{ abort() }` handles a
 * different implementation returns), and a second `register()`
 * while a generation stands is a no-op — so mount/unmount cycles
 * cannot double-register. Registration failures roll back and
 * degrade to the plain GUI instead of throwing.
 *
 * Each `register()` that starts a registration creates a new
 * generation with a monotone id and its own handles (TASK-499);
 * only the current generation may register/unregister. A
 * generation is confirmed only once every promise it collected
 * has settled, and a rejection of the current generation rolls
 * back that generation alone — no ghost tools, and the next
 * `register()` recovers with a fresh generation. A late
 * settlement from a superseded generation (e.g. a rejection
 * landing after dispose + re-register) is discarded without
 * touching the registry the current generation installed.
 *
 * TASK-589 adds session-local build tools (`build.plan` /
 * `build.prepare` / `build.status` / `build.cancel` /
 * `build.verify`, plus `build.execute` ONLY when a host executor
 * is injected) from `webmcp-build.ts`: the `game.*` passports
 * have no `web-mcp` surface, so these are announced after the
 * derived catalog, in `discover` / `describe` /
 * `capabilities.list` too, always with session identity
 * (project + revision fingerprint) in every result and never
 * claiming a native build the browser did not run. See that
 * module for the consent/cancel/host contract.
 *
 * TASK-628 adds catalog-derived runtime-session tools
 * (`runtime.launch` / `inspect` / `step` / `tape` / `batch` /
 * `cancel` / `close`) over the shared RuntimeService contract
 * (`webmcp-runtime-host.ts`): the page runs no simulation, so
 * these execute only against an injected loopback host executor;
 * without one they answer a typed `host_unavailable` block and
 * execute nothing (never a simulated receipt). With a host, the
 * service's own receipt/revision/call-cost ride the result
 * verbatim — the same final receipt MCP and Code Mode produce
 * for the same recorrido.
 *
 * Support detection is deliberately tolerant: `isSupported()` is
 * false unless a `modelContext.registerTool` function exists,
 * `register()` then registers nothing and returns false, and
 * neither path ever throws — an incompatible browser keeps the
 * plain GUI and the TASK-174 SDK remains the agent path.
 */

import {
  CUSTODY_PENDING_CODE,
  EFFECT_INDETERMINATE_CODE,
  EFFECT_NO_OP_CODE,
  EFFECT_UNCONFIRMED_CODE,
  EXPORT_NOT_AVAILABLE_CODE,
  HISTORY_FOCUS_NOT_RESTORED_CODE,
  HISTORY_SESSION_UNAVAILABLE_CODE,
  MALFORMED_DISPATCH_RESULT_CODE,
  MALFORMED_UNDO_RESULT_CODE,
  validateDispatchResultShape,
  type DispatchResult,
  type ReadResult,
  type SceneObservation,
  type UndoRedoResult,
} from "./EditorGateway";
import {
  verifyAddEffectOutcome,
  verifyCreateEffectOutcome,
  verifyDeleteEffectOutcome,
  verifyRemoveComponentEffectOutcome,
  verifyRenameEffectOutcome,
  verifyReparentEffectOutcome,
  verifySetComponentFieldEffectOutcome,
  verifySetComponentFieldMultipleEffectOutcome,
  type DispatchBeforeObservation,
  type DispatchEffectOutcome,
  type DispatchResult as ControllerDispatchResult,
} from "../hooks/scene-state-controller";
import { WEBMCP_CATALOG } from "./webmcp-catalog";
import {
  WebMcpBuildError,
  createWebMcpBuildSession,
  webmcpBuildCatalogEntries,
  type WebMcpBuildSession,
  type WebMcpHostBuildExecutor,
} from "./webmcp-build";
import type { WebMcpRuntimeHostExecutor } from "./webmcp-runtime-host";

/** One text content part of a WebMCP tool result. */
export interface WebMcpContentPart {
  type: "text";
  text: string;
}

/** Result returned by a WebMCP tool `execute`. */
export interface WebMcpToolResult {
  content: WebMcpContentPart[];
}

/** Tool descriptor handed to `modelContext.registerTool`. */
export interface WebMcpToolDescriptor {
  name: string;
  description: string;
  inputSchema: Record<string, unknown>;
  execute: (args: Record<string, unknown>) => Promise<WebMcpToolResult>;
}

/** Options accepted by `registerTool` (Chromium 151: `{ signal }`). */
export interface WebMcpRegisterOptions {
  signal?: AbortSignal;
}

/** Minimal `modelContext` surface the adapter relies on. */
export interface ModelContextLike {
  registerTool: (
    tool: WebMcpToolDescriptor,
    options?: WebMcpRegisterOptions,
  ) => unknown;
}

/** Selection snapshot supplied by the host workspace, when it has one. */
export interface WebMcpSelectionContext {
  selectedEntityId: string | null;
  selectedEntityIds: string[];
}

/**
 * Structural subset of `EditorGateway` the adapter needs. The real
 * gateway (`getEditorGateway()`) satisfies it; tests inject a gateway
 * built over a headless bridge (`createEditorGateway(bridge)`).
 */
export interface WebMcpGatewayLike {
  /**
   * ONE coherent snapshot+revision observation (TASK-498): the
   * adapter never recomposes a pair from separate snapshot and
   * revision reads — a mutation landing between them would
   * attribute the snapshot to another revision.
   */
  observeSceneSnapshot(maxAttempts?: number): Promise<SceneObservation>;
  dispatchCommand(envelope: unknown): Promise<DispatchResult>;
  /**
   * TASK-509: ONE attributed undo — the gateway returns the
   * operation's own snapshot/revision/log (or its typed failure
   * cause); the adapter never re-observes after the undo to
   * compose its result, so an interleaved mutation cannot be
   * credited as the undo (or its diagnosis).
   */
  undoScene(): Promise<UndoRedoResult>;
  bridge: {
    // Real export returns a JsValue (array of type ids); the
    // headless fake returns a JSON string — both are handled.
    list_schemas?: () => Promise<unknown> | unknown;
  } | null;
  /**
   * Playground graphic lane (TASK-269). Optional on this
   * structural interface so headless test gateways stay
   * valid; the live gateway implements both, and the
   * executors fail typed `store_error` when absent.
   */
  runPlaygroundFlow?: (flow: unknown) => Promise<ReadResult<unknown>>;
  getPlaygroundSnapshot?: () => Promise<ReadResult<unknown>>;
}

export interface WebMcpAdapterDeps {
  gateway: WebMcpGatewayLike;
  /**
   * Model-context surface to register on. `undefined` auto-detects
   * from `navigator`/`document`; `null` forces the unsupported path
   * (fallback).
   */
  modelContext?: ModelContextLike | null;
  /** Live selection getter for `inspect` context; omit when unknown. */
  getSelection?: () => WebMcpSelectionContext | null;
  /** Timestamp source for command-envelope metadata (tests pin it). */
  now?: () => number;
  /** Entity-id source for `entity.create` (tests pin it). */
  generateEntityId?: () => string;
  /**
   * TASK-589 session build lane. Omit to use the default
   * OPFS-backed session (no host: `build.execute` unannounced).
   */
  buildSession?: WebMcpBuildSession;
  /** Linked Studio/host executor for the default build session. */
  buildHostExecutor?: WebMcpHostBuildExecutor;
  /**
   * TASK-628 linked runtime-session host (loopback sidecar).
   * Omit when no host is linked: every `runtime.*` tool then
   * answers the typed `host_unavailable` block and executes
   * nothing on the host.
   */
  runtimeHostExecutor?: WebMcpRuntimeHostExecutor;
}

export interface WebMcpAdapter {
  /** True only when a usable `modelContext.registerTool` exists. */
  isSupported(): boolean;
  /**
   * Register all derived session tools. Returns false (registering
   * nothing) when WebMCP is unsupported or registration fails;
   * never throws.
   */
  register(): boolean;
  /** Abort any registration handles/signals the browser holds. */
  dispose(): void;
  /** The exact descriptors `register()` hands to `registerTool`. */
  tools(): WebMcpToolDescriptor[];
}

/** Default page size for `discover` (TASK-176 parity). */
const DEFAULT_DISCOVER_LIMIT = 20;
/** Hard page-size cap for list tools (TASK-176 parity). */
const MAX_PAGE_LIMIT = 100;
/** Default page size for `inspect` entities (TASK-176 parity). */
const DEFAULT_INSPECT_LIMIT = 20;

type ErrorCode = "not_found" | "invalid_input" | "store_error";

class ToolError extends Error {
  readonly code: ErrorCode;
  readonly extra: Record<string, unknown>;

  constructor(
    code: ErrorCode,
    message: string,
    extra: Record<string, unknown> = {},
  ) {
    super(message);
    this.code = code;
    this.extra = extra;
  }

  toPayload(tool: string): Record<string, unknown> {
    return {
      ok: false,
      tool,
      error: { code: this.code, message: this.message, ...this.extra },
    };
  }
}

function invalidInput(message: string): ToolError {
  return new ToolError("invalid_input", message);
}

function notFound(message: string): ToolError {
  return new ToolError("not_found", message);
}

function storeError(message: string, cause?: string): ToolError {
  return new ToolError("store_error", message, cause ? { cause } : {});
}

/**
 * Typed causes that describe an unavailable/failed backend lane,
 * not a caller mistake: their compatible public code is
 * `store_error` (TASK-498 — e.g. `export_not_available` must not
 * be relabelled `invalid_input`).
 */
const STORE_TYPED_CAUSES: ReadonlySet<string> = new Set([
  EXPORT_NOT_AVAILABLE_CODE,
  MALFORMED_DISPATCH_RESULT_CODE,
  EFFECT_UNCONFIRMED_CODE,
  EFFECT_INDETERMINATE_CODE,
  // TASK-509: history-seam backend states, never caller blame.
  MALFORMED_UNDO_RESULT_CODE,
  CUSTODY_PENDING_CODE,
  HISTORY_SESSION_UNAVAILABLE_CODE,
  HISTORY_FOCUS_NOT_RESTORED_CODE,
  "session_poisoned",
  "store_error",
  "apply_failed",
  "service_unavailable",
  "dispatch_execution_failed",
  "dispatch_kernel_error",
  // TASK-589 session build backend states, never caller blame.
  "consent_revoked",
  "host_disconnected",
  "host_unavailable",
  "host_failed",
  "prepare_failed",
  "cancelled",
]);

/** Compatible public code for an explicit typed cause (TASK-498). */
function publicCodeForTypedCause(cause: string): ErrorCode {
  if (cause === "not_found") return "not_found";
  // TASK-508: a legitimate no-op is neither a store failure nor a
  // confirmed mutation — the request asked for a state that
  // already held, so it surfaces as invalid_input with the
  // explicit `effect_no_op` cause preserved.
  if (cause === EFFECT_NO_OP_CODE) return "invalid_input";
  if (STORE_TYPED_CAUSES.has(cause)) return "store_error";
  return "invalid_input";
}

/**
 * ToolError carrying the kernel/gateway cause verbatim in
 * `error.cause` (TASK-498); `error.code` stays the compatible
 * public code derived from the cause — never from message text.
 */
function typedToolError(cause: string, message: string): ToolError {
  return new ToolError(publicCodeForTypedCause(cause), message, { cause });
}

/** Required non-empty string argument (TASK-176 `arg_string` parity). */
function argString(args: Record<string, unknown>, key: string): string {
  const value = args[key];
  if (typeof value === "string" && value.length > 0) return value;
  throw invalidInput(`argument \`${key}\` must be a non-empty string`);
}

/** Optional string argument; present-but-wrong-type is invalid input. */
function argOptString(
  args: Record<string, unknown>,
  key: string,
): string | undefined {
  const value = args[key];
  if (value === undefined || value === null) return undefined;
  if (typeof value === "string") return value;
  throw invalidInput(`argument \`${key}\` must be a string`);
}

/**
 * Bounded page `limit`: clamped to `1..=MAX_PAGE_LIMIT`; zero or
 * non-integer is invalid input, absent uses `default` (TASK-176 parity).
 */
function argLimit(args: Record<string, unknown>, defaultLimit: number): number {
  const value = args.limit;
  if (value === undefined || value === null) return defaultLimit;
  if (typeof value !== "number" || !Number.isInteger(value) || value < 0) {
    throw invalidInput("argument `limit` must be a positive integer");
  }
  if (value === 0) {
    throw invalidInput("argument `limit` must be at least 1");
  }
  return Math.min(value, MAX_PAGE_LIMIT);
}

/** Parse an offset cursor: absent/empty = 0, else a decimal offset. */
function argOffset(args: Record<string, unknown>, key: string): number {
  const value = args[key];
  if (value === undefined || value === null || value === "") return 0;
  if (typeof value === "number" && Number.isInteger(value) && value >= 0) {
    return value;
  }
  if (typeof value === "string" && /^\d+$/.test(value)) {
    return Number(value);
  }
  throw invalidInput(`argument \`${key}\` must be an offset cursor`);
}

/** One page of `items` from `offset`; returns page + next offset. */
function pageOf<T>(
  items: readonly T[],
  offset: number,
  limit: number,
): { items: T[]; nextOffset: number | null } {
  const start = Math.min(offset, items.length);
  const sliced = items.slice(start, start + limit);
  const end = start + sliced.length;
  return { items: [...sliced], nextOffset: end < items.length ? end : null };
}

interface SessionEntity {
  id: string;
  name: string;
  parent?: string;
  components: ReadonlyArray<{ type_id: string; values: unknown }>;
}

interface SessionDocument {
  version: string;
  scene_id: string;
  name: string;
  entities: SessionEntity[];
}

/**
 * Minimal scene-document shape (TASK-498): a snapshot that does
 * not carry a scene id, string name/version and an entities
 * array of id+name entities is malformed — it must surface as
 * an error, never be published as an empty-but-successful scene.
 * (`null` snapshot = no document open is handled by the caller.)
 */
function asDocument(value: unknown): SessionDocument | null {
  if (value === null || typeof value !== "object" || Array.isArray(value)) {
    return null;
  }
  const doc = value as Partial<SessionDocument>;
  if (typeof doc.scene_id !== "string" || doc.scene_id.length === 0) {
    return null;
  }
  if (typeof doc.name !== "string" || typeof doc.version !== "string") {
    return null;
  }
  if (!Array.isArray(doc.entities)) return null;
  for (const entity of doc.entities) {
    if (
      entity === null ||
      typeof entity !== "object" ||
      Array.isArray(entity)
    ) {
      return null;
    }
    const candidate = entity as Partial<SessionEntity>;
    if (
      typeof candidate.id !== "string" ||
      candidate.id.length === 0 ||
      typeof candidate.name !== "string"
    ) {
      return null;
    }
    if (
      candidate.components !== undefined &&
      !Array.isArray(candidate.components)
    ) {
      return null;
    }
  }
  return {
    version: doc.version,
    scene_id: doc.scene_id,
    name: doc.name,
    entities: doc.entities,
  };
}

function entitySummary(entity: SessionEntity): Record<string, unknown> {
  const summary: Record<string, unknown> = {
    id: entity.id,
    name: entity.name,
    component_count: entity.components?.length ?? 0,
  };
  if (entity.parent) summary.parent = entity.parent;
  return summary;
}

/**
 * Detect a usable WebMCP `modelContext`. Chromium exposes the
 * imperative API on `navigator` (151) and on `document` only in
 * newer builds (160/161, probed TASK-196), so both are checked,
 * navigator first. Returns null when absent — the
 * unsupported/fallback case. Never throws.
 */
export function detectModelContext(
  nav: { modelContext?: unknown } | null | undefined = defaultNavigator(),
  doc: { modelContext?: unknown } | null | undefined = defaultDocument(),
): ModelContextLike | null {
  try {
    for (const candidate of [nav?.modelContext, doc?.modelContext]) {
      const mc = candidate as Partial<ModelContextLike> | undefined;
      if (mc && typeof mc.registerTool === "function") {
        return mc as ModelContextLike;
      }
    }
  } catch {
    // A throwing accessor must not break app startup either.
  }
  return null;
}

function defaultNavigator(): { modelContext?: unknown } | null {
  if (typeof navigator === "undefined") return null;
  return navigator as { modelContext?: unknown };
}

function defaultDocument(): { modelContext?: unknown } | null {
  if (typeof document === "undefined") return null;
  return document as { modelContext?: unknown };
}

function toolResult(payload: Record<string, unknown>): WebMcpToolResult {
  return { content: [{ type: "text", text: JSON.stringify(payload) }] };
}

function errorResult(tool: string, error: ToolError): WebMcpToolResult {
  return toolResult(error.toPayload(tool));
}

/**
 * Legacy lane only (TASK-498): map a dispatcher rejection WITHOUT
 * an explicit typed code onto the TASK-176 semantic codes by
 * text — unknown-entity/not-found rejections stay `not_found`,
 * every other refusal (cycle, validation, …) is `invalid_input`.
 * When `DispatchResult.code` is present it is authoritative and
 * this text mapping never runs.
 */
function dispatchErrorCode(message: string): ErrorCode {
  return /not[\s_]*found/i.test(message) ? "not_found" : "invalid_input";
}

/** GUI-parity entity id (`useSceneHandlers.handleCreateEntity`). */
function defaultGenerateEntityId(): string {
  return `ent_${Date.now()}_${Math.floor(Math.random() * 1e6).toString(36)}`;
}

type Executor = (
  args: Record<string, unknown>,
) => Promise<Record<string, unknown>>;

interface ExecutorMeta {
  description: string;
  inputSchema: Record<string, unknown>;
}

const PAGE_PROPS = {
  limit: { type: "integer", minimum: 1, maximum: MAX_PAGE_LIMIT },
};

/** Create a WebMCP adapter over one graphic session (one gateway). */
export function createWebMcpAdapter(deps: WebMcpAdapterDeps): WebMcpAdapter {
  const modelContext =
    deps.modelContext === undefined ? detectModelContext() : deps.modelContext;
  const now = deps.now ?? Date.now;
  const generateEntityId = deps.generateEntityId ?? defaultGenerateEntityId;
  // TASK-589: session build lane (OPFS-backed by default; a host
  // executor is injected only when Studio is really linked).
  const buildSession: WebMcpBuildSession =
    deps.buildSession ??
    createWebMcpBuildSession({ hostExecutor: deps.buildHostExecutor });

  /** Derived catalog + session build entries, catalog first. */
  function allCatalogItems(): Array<Record<string, unknown>> {
    return [
      ...WEBMCP_CATALOG.map((entry) => catalogItem(entry)),
      ...webmcpBuildCatalogEntries(buildSession.hasHost()),
    ];
  }

  /** Run a session build call, mapping its typed cause verbatim. */
  async function runBuild(
    call: () => Promise<Record<string, unknown>>,
  ): Promise<Record<string, unknown>> {
    try {
      return await call();
    } catch (error) {
      if (error instanceof WebMcpBuildError) {
        throw typedToolError(error.cause, error.message);
      }
      throw error;
    }
  }

  /**
   * TASK-628 runtime-session call: validate the thin argument
   * shape, refuse honestly when no host is linked
   * (`host_unavailable`, nothing executed — the page holds no
   * simulation to fall back to), otherwise forward verbatim to
   * the host executor. Service error causes ride verbatim in
   * `error.cause`; transport failure is typed `host_failed`.
   */
  async function runRuntime(
    tool: string,
    args: Record<string, unknown>,
  ): Promise<Record<string, unknown>> {
    if (tool === "runtime.launch") {
      argString(args, "path");
    } else {
      argString(args, "session_id");
    }
    if (tool === "runtime.tape" && !Array.isArray(args.tape)) {
      throw invalidInput("argument `tape` must be an array of input objects");
    }
    if (
      tool === "runtime.batch" &&
      (!Array.isArray(args.ops) || args.ops.length === 0)
    ) {
      throw invalidInput("argument `ops` must be a non-empty array");
    }
    const host = deps.runtimeHostExecutor;
    if (!host) {
      throw typedToolError(
        "host_unavailable",
        `no runtime host linked: ${tool} was not executed (the page runs no simulation; link the Studio host sidecar to drive a session)`,
      );
    }
    let outcome;
    try {
      outcome = await host.dispatch(tool, args);
    } catch (error) {
      throw typedToolError(
        "host_failed",
        error instanceof Error ? error.message : String(error),
      );
    }
    if (outcome.ok) {
      return { ok: true, tool, ...(outcome.result ?? {}) };
    }
    const serviceError = outcome.error ?? {
      code: "store_error",
      message: "runtime host dispatch failed",
    };
    throw new ToolError(
      publicCodeForTypedCause(serviceError.code),
      serviceError.message,
      { cause: serviceError.code },
    );
  }
  // TASK-499: registration is isolated by generation. Every
  // register() attempt that starts a new registration gets the next
  // monotone generation id and its own handles; only the current
  // generation may register/unregister, so a late settlement from a
  // superseded generation is discarded instead of rolling back the
  // tools a newer generation already installed.
  let generationCounter = 0;
  interface RegistrationGeneration {
    id: number;
    controllers: AbortController[];
    abortables: Array<{ abort: () => void }>;
    pending: number;
  }
  let currentGeneration: RegistrationGeneration | null = null;

  async function openDocument(): Promise<{
    doc: SessionDocument;
    revision: string | null;
  }> {
    // TASK-498: ONE coherent observation — the snapshot and its
    // revision are the pair the gateway captured together; never
    // recompose them from separate reads a mutation could split.
    const observation = await deps.gateway.observeSceneSnapshot();
    if (observation.status === "ok") {
      if (observation.snapshot === null || observation.snapshot === undefined) {
        throw notFound("no scene document is open in the graphic session");
      }
      const doc = asDocument(observation.snapshot);
      if (!doc) {
        throw storeError(
          "scene snapshot is not a valid scene document",
          "malformed_document",
        );
      }
      return { doc, revision: observation.revision };
    }
    if (observation.status === "unstable") {
      // Nothing is attributed: publishing any snapshot here would
      // pin it to a revision it may not belong to.
      throw storeError(
        `scene observation unstable after ${observation.attempts} attempts`,
        "unstable",
      );
    }
    if (observation.status === "contended") {
      throw storeError(
        `scene session not readable (${observation.access}); nothing was read`,
        observation.access,
      );
    }
    throw observation.code
      ? typedToolError(observation.code, observation.error)
      : storeError(observation.error);
  }

  /** Scene summary fields shared by the success envelopes (TASK-176 parity). */
  function sceneSummary(doc: SessionDocument, revision: string | null) {
    return {
      revision,
      scene_id: doc.scene_id,
      name: doc.name,
      version: doc.version,
      entity_count: doc.entities.length,
    };
  }

  /**
   * TASK-508 dispatch gate: observe the coherent pre-state, run
   * the command, validate the result FORM, then confirm the
   * requested EFFECT in the result's own snapshot (shared-port
   * `verify*EffectOutcome`, never duplicated here) before
   * accrediting anything. A malformed, unconfirmed,
   * indeterminate or no-op outcome throws its typed cause —
   * never `ok: true`.
   */
  async function dispatch(
    tool: string,
    command: Record<string, unknown>,
    verifyEffect: (
      result: ControllerDispatchResult,
      before: DispatchBeforeObservation,
    ) => DispatchEffectOutcome,
  ): Promise<Record<string, unknown>> {
    const beforeDoc = await openDocument();
    const before: DispatchBeforeObservation = {
      snapshot: beforeDoc.doc,
      revision: beforeDoc.revision,
    };
    const envelope = {
      command,
      metadata: { authorship: "agent:webmcp", timestamp: now() },
    };
    const result = await deps.gateway.dispatchCommand(envelope);
    // TASK-508: form first (an unreadable result cannot confirm
    // anything; a stub gateway may hand back anything at runtime).
    const shape = validateDispatchResultShape(result);
    if (!shape.ok) {
      throw typedToolError(
        shape.code,
        `dispatch result for ${tool} is malformed: ${shape.cause}`,
      );
    }
    if (result.error) {
      // TASK-498: an explicit typed code is authoritative — keep
      // it verbatim as `error.cause` and derive the compatible
      // public code from it, never from the message text. Text
      // mapping survives only for legacy code-less rejections.
      const typedCause =
        typeof result.code === "string" && result.code.length > 0
          ? result.code
          : undefined;
      throw typedCause
        ? typedToolError(typedCause, result.error)
        : new ToolError(dispatchErrorCode(result.error), result.error);
    }
    // The gateway and controller spell `DispatchResult` with
    // different snapshot types (`unknown` vs `SceneDocument`);
    // the form is already validated above, so this single cast
    // is the seam between the two spellings.
    const outcome = verifyEffect(
      result as unknown as ControllerDispatchResult,
      before,
    );
    if (outcome.kind !== "confirmed") {
      if (outcome.kind === "error") {
        if (outcome.unavailable) {
          throw storeError(outcome.cause, EXPORT_NOT_AVAILABLE_CODE);
        }
        throw outcome.code
          ? typedToolError(outcome.code, outcome.cause)
          : typedToolError(EFFECT_UNCONFIRMED_CODE, outcome.cause);
      }
      if (outcome.kind === "malformed") {
        throw typedToolError(MALFORMED_DISPATCH_RESULT_CODE, outcome.cause);
      }
      if (outcome.kind === "unconfirmed") {
        throw typedToolError(EFFECT_UNCONFIRMED_CODE, outcome.cause);
      }
      if (outcome.kind === "indeterminate") {
        throw typedToolError(EFFECT_INDETERMINATE_CODE, outcome.cause);
      }
      throw typedToolError(EFFECT_NO_OP_CODE, outcome.cause);
    }
    // TASK-498: the revision is the one captured with THIS result
    // (`null` = explicitly unknown, e.g. async bridge); never a
    // token read afterwards, which could credit a foreign mutation.
    return {
      ok: true,
      tool,
      revision: result.revision ?? null,
      inverse_available:
        result.inverse !== undefined && result.inverse !== null,
    };
  }

  function catalogItem(entry: (typeof WEBMCP_CATALOG)[number]) {
    return {
      id: entry.passportId,
      api: entry.api,
      operation: entry.toolName,
      status: entry.status,
      adapter: entry.adapter,
      effect: entry.effect,
      required_permission: entry.requiredPermission,
      contract: entry.contract,
    };
  }

  async function discover(
    args: Record<string, unknown>,
  ): Promise<Record<string, unknown>> {
    const query = argOptString(args, "query") ?? "";
    const api = argOptString(args, "api");
    const status = argOptString(args, "status");
    if (status !== undefined && status !== "available") {
      throw invalidInput(
        "argument `status` must be available, ui-only or not-implemented, got " +
          status,
      );
    }
    const limit = argLimit(args, DEFAULT_DISCOVER_LIMIT);
    const offset = argOffset(args, "cursor");
    const needle = query.toLowerCase();
    const matched = allCatalogItems().filter(
      (item) =>
        (api === undefined || item.api === api) &&
        (needle === "" ||
          String(item.id).toLowerCase().includes(needle) ||
          String(item.operation).toLowerCase().includes(needle)),
    );
    const { items, nextOffset } = pageOf(matched, offset, limit);
    return {
      ok: true,
      tool: "discover",
      total: matched.length,
      limit,
      items,
      next_cursor: nextOffset === null ? null : String(nextOffset),
    };
  }

  function describe(args: Record<string, unknown>): Record<string, unknown> {
    const id = argString(args, "id");
    const entry = WEBMCP_CATALOG.find(
      (candidate) =>
        candidate.passportId === id ||
        candidate.toolName === id ||
        `${candidate.api}.${candidate.operation}` === id ||
        candidate.operation === id,
    );
    if (entry) {
      return {
        ok: true,
        tool: "describe",
        ...catalogItem(entry),
        description: EXECUTOR_META[entry.toolName]?.description ?? "",
        webmcp_tool: entry.toolName,
      };
    }
    // TASK-589 session build tools (not passport-derived).
    const sessionEntry = webmcpBuildCatalogEntries(buildSession.hasHost()).find(
      (candidate) => candidate.id === id || candidate.operation === id,
    );
    if (sessionEntry) {
      return {
        ok: true,
        tool: "describe",
        ...sessionEntry,
        description: EXECUTOR_META[sessionEntry.operation]?.description ?? "",
        webmcp_tool: sessionEntry.operation,
        session_identity: {
          note:
            "every build result carries identity {project_name, project_version, revision}",
        },
      };
    }
    throw notFound(`capability not found: ${id}`);
  }

  async function capabilitiesList(
    args: Record<string, unknown>,
  ): Promise<Record<string, unknown>> {
    const limit = argLimit(args, DEFAULT_DISCOVER_LIMIT);
    const offset = argOffset(args, "cursor");
    const all = allCatalogItems();
    const { items, nextOffset } = pageOf(all, offset, limit);
    return {
      ok: true,
      tool: "capabilities.list",
      total: all.length,
      limit,
      items,
      next_cursor: nextOffset === null ? null : String(nextOffset),
    };
  }

  async function inspect(
    args: Record<string, unknown>,
  ): Promise<Record<string, unknown>> {
    const path = argOptString(args, "path");
    if (path) {
      throw invalidInput(
        "the graphic-session `inspect` has no `path` argument; it inspects the open document",
      );
    }
    const limit = argLimit(args, DEFAULT_INSPECT_LIMIT);
    const offset = argOffset(args, "offset");
    const { doc, revision } = await openDocument();
    const { items, nextOffset } = pageOf(doc.entities, offset, limit);
    const payload: Record<string, unknown> = {
      ok: true,
      tool: "inspect",
      ...sceneSummary(doc, revision),
      entities: items.map(entitySummary),
      next_offset: nextOffset,
    };
    const selection = deps.getSelection?.();
    if (selection) {
      payload.selection = {
        selected_entity_id: selection.selectedEntityId,
        selected_entity_ids: [...selection.selectedEntityIds],
      };
    }
    return payload;
  }

  async function sceneGet(): Promise<Record<string, unknown>> {
    const { doc, revision } = await openDocument();
    return { ok: true, tool: "scene.get", ...sceneSummary(doc, revision) };
  }

  async function entityCreate(
    args: Record<string, unknown>,
  ): Promise<Record<string, unknown>> {
    const name = argString(args, "name");
    let components: unknown = [];
    if (args.components !== undefined && args.components !== null) {
      if (!Array.isArray(args.components)) {
        throw invalidInput("argument `components` must be an array");
      }
      components = args.components;
    }
    const entityId = generateEntityId();
    const payload = await dispatch(
      "entity.create",
      {
        type: "CreateEntity",
        id: entityId,
        name,
        components,
      },
      (result, before) => verifyCreateEffectOutcome(result, entityId, before),
    );
    return { ...payload, entity_id: entityId, name };
  }

  async function entityRename(
    args: Record<string, unknown>,
  ): Promise<Record<string, unknown>> {
    const entityId = argString(args, "entity_id");
    const newName = argString(args, "new_name");
    const payload = await dispatch(
      "entity.rename",
      {
        type: "RenameEntity",
        entity_id: entityId,
        new_name: newName,
      },
      (result, before) =>
        verifyRenameEffectOutcome(result, entityId, newName, before),
    );
    return { ...payload, entity_id: entityId };
  }

  async function entityDelete(
    args: Record<string, unknown>,
  ): Promise<Record<string, unknown>> {
    const entityId = argString(args, "entity_id");
    const payload = await dispatch(
      "entity.delete",
      {
        type: "DeleteEntity",
        id: entityId,
      },
      (result, before) => verifyDeleteEffectOutcome(result, [entityId], before),
    );
    return { ...payload, entity_id: entityId };
  }

  async function entityGet(
    args: Record<string, unknown>,
  ): Promise<Record<string, unknown>> {
    const entityId = argString(args, "entity_id");
    const { doc, revision } = await openDocument();
    const entity = doc.entities.find((candidate) => candidate.id === entityId);
    if (!entity) {
      throw notFound(`entity not found: ${entityId}`);
    }
    return {
      ok: true,
      tool: "entity.get",
      revision,
      entity: {
        id: entity.id,
        name: entity.name,
        ...(entity.parent ? { parent: entity.parent } : {}),
        components: entity.components ?? [],
      },
    };
  }

  async function entityList(
    args: Record<string, unknown>,
  ): Promise<Record<string, unknown>> {
    const limit = argLimit(args, DEFAULT_INSPECT_LIMIT);
    const offset = argOffset(args, "offset");
    const { doc, revision } = await openDocument();
    const { items, nextOffset } = pageOf(doc.entities, offset, limit);
    return {
      ok: true,
      tool: "entity.list",
      revision,
      scene_id: doc.scene_id,
      total: doc.entities.length,
      limit,
      entities: items.map(entitySummary),
      next_offset: nextOffset,
    };
  }

  async function entityReparent(
    args: Record<string, unknown>,
  ): Promise<Record<string, unknown>> {
    const entityId = argString(args, "entity_id");
    const newParent = argOptString(args, "new_parent");
    const command: Record<string, unknown> = {
      type: "ReparentEntity",
      entity_id: entityId,
    };
    if (newParent !== undefined && newParent !== "") {
      command.new_parent = newParent;
    }
    const payload = await dispatch(
      "entity.reparent",
      command,
      (result, before) =>
        verifyReparentEffectOutcome(
          result,
          entityId,
          newParent ? newParent : null,
          before,
        ),
    );
    return { ...payload, entity_id: entityId, new_parent: newParent ?? null };
  }

  async function componentAdd(
    args: Record<string, unknown>,
  ): Promise<Record<string, unknown>> {
    const entityId = argString(args, "entity_id");
    const typeId = argString(args, "type_id");
    let values: unknown = {};
    if (args.values !== undefined && args.values !== null) {
      if (typeof args.values !== "object" || Array.isArray(args.values)) {
        throw invalidInput("argument `values` must be an object");
      }
      values = args.values;
    }
    const payload = await dispatch(
      "component.add",
      {
        type: "AddComponent",
        entity_id: entityId,
        type_id: typeId,
        values,
      },
      (result, before) =>
        verifyAddEffectOutcome(
          result,
          entityId,
          typeId,
          values as Record<string, unknown>,
          before,
        ),
    );
    return { ...payload, entity_id: entityId, type_id: typeId };
  }

  async function componentRemove(
    args: Record<string, unknown>,
  ): Promise<Record<string, unknown>> {
    const entityId = argString(args, "entity_id");
    const typeId = argString(args, "type_id");
    const payload = await dispatch(
      "component.remove",
      {
        type: "RemoveComponent",
        entity_id: entityId,
        type_id: typeId,
      },
      (result, before) =>
        verifyRemoveComponentEffectOutcome(result, entityId, typeId, before),
    );
    return { ...payload, entity_id: entityId, type_id: typeId };
  }

  async function componentSetField(
    args: Record<string, unknown>,
  ): Promise<Record<string, unknown>> {
    const entityId = argString(args, "entity_id");
    const typeId = argString(args, "type_id");
    const fieldPath = argString(args, "field_path");
    if (!("value" in args) || args.value === undefined) {
      throw invalidInput("argument `value` is required");
    }
    const payload = await dispatch(
      "component.set_field",
      {
        type: "SetComponentField",
        entity_id: entityId,
        type_id: typeId,
        field_path: fieldPath,
        value: args.value,
      },
      (result, before) =>
        verifySetComponentFieldEffectOutcome(
          result,
          entityId,
          typeId,
          fieldPath,
          args.value,
          before,
        ),
    );
    return {
      ...payload,
      entity_id: entityId,
      type_id: typeId,
      field_path: fieldPath,
    };
  }

  async function componentSetFieldMultiple(
    args: Record<string, unknown>,
  ): Promise<Record<string, unknown>> {
    const entityIds = args.entity_ids;
    if (
      !Array.isArray(entityIds) ||
      entityIds.length === 0 ||
      entityIds.some((id) => typeof id !== "string" || id.length === 0)
    ) {
      throw invalidInput(
        "argument `entity_ids` must be a non-empty array of entity ids",
      );
    }
    const typeId = argString(args, "type_id");
    const fieldPath = argString(args, "field_path");
    if (!("value" in args) || args.value === undefined) {
      throw invalidInput("argument `value` is required");
    }
    const payload = await dispatch(
      "component.set_field_multiple",
      {
        type: "SetComponentFieldOnMultiple",
        entity_ids: entityIds,
        type_id: typeId,
        field_path: fieldPath,
        value: args.value,
      },
      (result, before) =>
        verifySetComponentFieldMultipleEffectOutcome(
          result,
          entityIds as string[],
          typeId,
          fieldPath,
          args.value,
          before,
        ),
    );
    return {
      ...payload,
      entity_ids: [...entityIds],
      type_id: typeId,
      field_path: fieldPath,
    };
  }

  async function componentSchemas(): Promise<Record<string, unknown>> {
    const listSchemas = deps.gateway.bridge?.list_schemas;
    if (!listSchemas) {
      throw storeError(
        "schema listing export not available on the session bridge",
        EXPORT_NOT_AVAILABLE_CODE,
      );
    }
    let raw: unknown;
    try {
      raw = await listSchemas();
    } catch (error) {
      throw storeError(error instanceof Error ? error.message : String(error));
    }
    let parsed: unknown = raw;
    if (typeof raw === "string") {
      try {
        parsed = JSON.parse(raw);
      } catch {
        throw storeError("schema listing is not valid JSON");
      }
    }
    const schemas = Array.isArray(parsed)
      ? parsed
      : (parsed as { schemas?: unknown })?.schemas;
    if (!Array.isArray(schemas)) {
      throw storeError("schema listing has no schemas array");
    }
    return {
      ok: true,
      tool: "component.schemas",
      total: schemas.length,
      schemas: schemas.slice(0, MAX_PAGE_LIMIT),
      truncated: schemas.length > MAX_PAGE_LIMIT,
    };
  }

  async function playgroundRun(
    args: Record<string, unknown>,
  ): Promise<Record<string, unknown>> {
    const flow = args.flow;
    if (flow === null || typeof flow !== "object" || Array.isArray(flow)) {
      throw invalidInput("argument `flow` must be a playground flow object");
    }
    const candidate = flow as { flow_id?: unknown; steps?: unknown };
    if (
      typeof candidate.flow_id !== "string" ||
      candidate.flow_id.length === 0
    ) {
      throw invalidInput("argument `flow.flow_id` must be a non-empty string");
    }
    if (!Array.isArray(candidate.steps) || candidate.steps.length === 0) {
      throw invalidInput("argument `flow.steps` must be a non-empty array");
    }
    const run = deps.gateway.runPlaygroundFlow;
    if (!run) {
      throw storeError(
        "playground graphic lane not available on this gateway (no runPlaygroundFlow)",
        EXPORT_NOT_AVAILABLE_CODE,
      );
    }
    const result = await run(flow);
    if (!result.ok) {
      throw storeError(`playground flow failed: ${result.error}`, result.code);
    }
    return {
      ok: true,
      tool: "playground.run",
      ...(result.value as Record<string, unknown>),
    };
  }

  async function playgroundSnapshot(): Promise<Record<string, unknown>> {
    const read = deps.gateway.getPlaygroundSnapshot;
    if (!read) {
      throw storeError(
        "playground graphic lane not available on this gateway (no getPlaygroundSnapshot)",
        EXPORT_NOT_AVAILABLE_CODE,
      );
    }
    const result = await read();
    if (!result.ok) {
      throw storeError(
        `playground snapshot read failed: ${result.error}`,
        result.code,
      );
    }
    return {
      ok: true,
      tool: "playground.snapshot",
      ...(result.value as Record<string, unknown>),
    };
  }

  /**
   * TASK-509: undo attributed to its own operation. The gateway
   * result carries the undo's snapshot/revision/log captured in
   * the operation's own gesture — this executor never re-reads
   * the scene afterwards, so a mutation interleaved between the
   * undo running and this result being composed cannot be
   * credited as the undo's effect (its revision, its entity
   * count, its log) nor smuggle its error in as the undo's
   * diagnosis. Failures keep their typed cause: empty history
   * (`nothing_to_undo`, nothing ran, no retry), never-ran backend
   * refusals, and the applied-but-unlanded case
   * (`focus_not_restored` + `applied: true`, operation DID run
   * detached — do not repeat it) stay distinct.
   */
  async function sceneUndo(): Promise<Record<string, unknown>> {
    const result = await deps.gateway.undoScene();
    if (!result.ok) {
      throw new ToolError(publicCodeForTypedCause(result.code), result.error, {
        cause: result.code,
        applied: result.applied,
        ...(result.revision !== undefined ? { revision: result.revision } : {}),
      });
    }
    const doc = asDocument(result.snapshot);
    if (!doc) {
      throw storeError(
        "undo snapshot is not a valid scene document",
        "malformed_document",
      );
    }
    return {
      ok: true,
      tool: "scene.undo",
      ...sceneSummary(doc, result.revision),
      history: result.log,
    };
  }

  /** Graphic-session executors keyed by derived tool name. */
  const EXECUTORS: Record<string, Executor> = {
    discover,
    describe: async (args) => describe(args),
    inspect,
    "scene.get": async () => sceneGet(),
    "capabilities.list": capabilitiesList,
    "entity.create": entityCreate,
    "entity.rename": entityRename,
    "entity.delete": entityDelete,
    "entity.get": entityGet,
    "entity.list": entityList,
    "entity.reparent": entityReparent,
    "component.add": componentAdd,
    "component.remove": componentRemove,
    "component.set_field": componentSetField,
    "component.set_field_multiple": componentSetFieldMultiple,
    "component.schemas": async () => componentSchemas(),
    "scene.undo": async () => sceneUndo(),
    "playground.run": playgroundRun,
    "playground.snapshot": async () => playgroundSnapshot(),
    // TASK-589 session build lane (`webmcp-build.ts`).
    "build.plan": async (args) => runBuild(() => buildSession.plan(args)),
    "build.prepare": async (args) => runBuild(() => buildSession.prepare(args)),
    "build.execute": async (args) => runBuild(() => buildSession.execute(args)),
    "build.status": async (args) => runBuild(() => buildSession.status(args)),
    "build.cancel": async (args) => runBuild(() => buildSession.cancel(args)),
    "build.verify": async (args) => runBuild(() => buildSession.verify(args)),
    // TASK-628 runtime-session lane: host-backed only (see
    // runRuntime); no host => typed host_unavailable block.
    "runtime.launch": async (args) => runRuntime("runtime.launch", args),
    "runtime.inspect": async (args) => runRuntime("runtime.inspect", args),
    "runtime.step": async (args) => runRuntime("runtime.step", args),
    "runtime.tape": async (args) => runRuntime("runtime.tape", args),
    "runtime.batch": async (args) => runRuntime("runtime.batch", args),
    "runtime.cancel": async (args) => runRuntime("runtime.cancel", args),
    "runtime.close": async (args) => runRuntime("runtime.close", args),
  };

  function wrap(name: string, run: Executor): WebMcpToolDescriptor["execute"] {
    return async (args) => {
      try {
        return toolResult(await run(args ?? {}));
      } catch (error) {
        if (error instanceof ToolError) return errorResult(name, error);
        return errorResult(
          name,
          storeError(error instanceof Error ? error.message : String(error)),
        );
      }
    };
  }

  // Tool set derives from the catalog; a catalog entry without a
  // session executor is skipped here and caught by the node proof
  // (descriptor count must equal catalog count). TASK-589 session
  // build tools append after the derived set; `build.execute` is
  // announced only when a host executor is linked (effective ops
  // only — no host channel exists in the page today).
  const descriptors: WebMcpToolDescriptor[] = WEBMCP_CATALOG.filter(
    (entry) => EXECUTORS[entry.toolName] !== undefined,
  ).map((entry) => {
    const meta = EXECUTOR_META[entry.toolName];
    return {
      name: entry.toolName,
      description: meta?.description ?? entry.contract,
      inputSchema: meta?.inputSchema ?? { type: "object", properties: {} },
      execute: wrap(entry.toolName, EXECUTORS[entry.toolName]),
    };
  });
  for (const entry of webmcpBuildCatalogEntries(buildSession.hasHost())) {
    const meta = EXECUTOR_META[entry.operation];
    descriptors.push({
      name: entry.operation,
      description: meta?.description ?? entry.contract,
      inputSchema: meta?.inputSchema ?? { type: "object", properties: {} },
      execute: wrap(entry.operation, EXECUTORS[entry.operation]),
    });
  }

  /** Abort every handle owned by one generation (best-effort). */
  function abortGeneration(generation: RegistrationGeneration): void {
    for (const controller of generation.controllers) {
      try {
        controller.abort();
      } catch {
        // Best-effort cleanup only.
      }
    }
    for (const handle of generation.abortables) {
      try {
        handle.abort();
      } catch {
        // Best-effort cleanup only.
      }
    }
    generation.controllers = [];
    generation.abortables = [];
  }

  /**
   * Roll back only `generation`: abort its own handles and, when it
   * is still the current generation, clear it so a later register()
   * starts a fresh generation. A superseded generation owns no
   * current state — rolling it back never touches the registry the
   * current generation installed.
   */
  function rollbackGeneration(generation: RegistrationGeneration): void {
    abortGeneration(generation);
    if (currentGeneration === generation) {
      currentGeneration = null;
    }
  }

  return {
    isSupported: () => modelContext !== null,
    tools: () => [...descriptors],
    register(): boolean {
      if (!modelContext) return false;
      // A standing generation (pending or confirmed) makes
      // register() an idempotent no-op: mount/unmount cycles cannot
      // double-register while a generation is current.
      if (currentGeneration !== null) return true;
      const generation: RegistrationGeneration = {
        id: ++generationCounter,
        controllers: [],
        abortables: [],
        pending: 0,
      };
      currentGeneration = generation;
      try {
        for (const tool of descriptors) {
          const controller = new AbortController();
          generation.controllers.push(controller);
          const returned = modelContext.registerTool(tool, {
            signal: controller.signal,
          });
          if (
            returned !== null &&
            typeof returned === "object" &&
            typeof (returned as { then?: unknown }).then === "function"
          ) {
            // Chromium returns a promise per tool. The generation
            // is only confirmed once its pending count settles to
            // zero; a rejection of the CURRENT generation rolls
            // back that generation alone (no ghost tools, and the
            // next register() recovers with a fresh generation),
            // while a late settlement of a superseded generation
            // is discarded without touching the current registry.
            generation.pending += 1;
            Promise.resolve(returned as Promise<unknown>).then(
              () => {
                generation.pending -= 1;
              },
              () => {
                generation.pending -= 1;
                if (currentGeneration !== generation) return;
                rollbackGeneration(generation);
              },
            );
          } else if (
            returned !== null &&
            typeof returned === "object" &&
            typeof (returned as { abort?: unknown }).abort === "function"
          ) {
            generation.abortables.push(returned as { abort: () => void });
          }
        }
        return true;
      } catch {
        rollbackGeneration(generation);
        return false;
      }
    },
    dispose(): void {
      if (currentGeneration === null) return;
      const generation = currentGeneration;
      // Supersede first: any late settlement of this generation is
      // then discarded instead of acting on a newer registration.
      currentGeneration = null;
      abortGeneration(generation);
    },
  };
}

const EXECUTOR_META: Record<string, ExecutorMeta> = {
  discover: {
    description:
      "Discover graphic-session tools from the derived WebMCP catalog, with optional query/api/status filters and offset pagination.",
    inputSchema: {
      type: "object",
      properties: {
        query: { type: "string" },
        api: { type: "string" },
        status: {
          type: "string",
          enum: ["available", "ui-only", "not-implemented"],
        },
        limit: PAGE_PROPS.limit,
        cursor: { type: "string" },
      },
    },
  },
  describe: {
    description:
      "Describe one derived session tool by passport id, tool name, or api.operation; includes effect, required permission, and contract.",
    inputSchema: {
      type: "object",
      properties: { id: { type: "string" } },
      required: ["id"],
    },
  },
  inspect: {
    description:
      "Inspect the open scene document: metadata plus a bounded page of entities (limit/offset) and selection context when available. No path argument — the open document is the scope.",
    inputSchema: {
      type: "object",
      properties: {
        limit: PAGE_PROPS.limit,
        offset: { type: "integer", minimum: 0 },
      },
    },
  },
  "scene.get": {
    description:
      "Get open-scene metadata (revision, id, name, version, entity count) without the document body.",
    inputSchema: { type: "object", properties: {} },
  },
  "capabilities.list": {
    description:
      "List the derived WebMCP catalog entries (passport id, effect, required permission, contract) with offset pagination.",
    inputSchema: {
      type: "object",
      properties: {
        limit: PAGE_PROPS.limit,
        cursor: { type: "string" },
      },
    },
  },
  "entity.create": {
    description:
      "Create an entity in the open document through the session dispatcher; visible immediately and undoable. The server generates the entity id (GUI-parity scheme) and returns it.",
    inputSchema: {
      type: "object",
      properties: {
        name: { type: "string" },
        components: { type: "array" },
      },
      required: ["name"],
    },
  },
  "entity.rename": {
    description:
      "Rename an entity in the open document via the session dispatcher; visible immediately and undoable.",
    inputSchema: {
      type: "object",
      properties: {
        entity_id: { type: "string" },
        new_name: { type: "string" },
      },
      required: ["entity_id", "new_name"],
    },
  },
  "entity.delete": {
    description:
      "Delete an entity from the open document via the session dispatcher (children are reparented to root); undoable.",
    inputSchema: {
      type: "object",
      properties: { entity_id: { type: "string" } },
      required: ["entity_id"],
    },
  },
  "entity.get": {
    description:
      "Get one entity from the open document by id, including its components.",
    inputSchema: {
      type: "object",
      properties: { entity_id: { type: "string" } },
      required: ["entity_id"],
    },
  },
  "entity.list": {
    description:
      "List a bounded page of entities in the open document (limit/offset).",
    inputSchema: {
      type: "object",
      properties: {
        limit: PAGE_PROPS.limit,
        offset: { type: "integer", minimum: 0 },
      },
    },
  },
  "entity.reparent": {
    description:
      "Move an entity under a new parent in the open document (omit new_parent for root) via the session dispatcher; undoable.",
    inputSchema: {
      type: "object",
      properties: {
        entity_id: { type: "string" },
        new_parent: { type: "string" },
      },
      required: ["entity_id"],
    },
  },
  "component.add": {
    description:
      "Attach a component instance to an entity in the open document via the session dispatcher; undoable.",
    inputSchema: {
      type: "object",
      properties: {
        entity_id: { type: "string" },
        type_id: { type: "string" },
        values: { type: "object" },
      },
      required: ["entity_id", "type_id"],
    },
  },
  "component.remove": {
    description:
      "Remove a component instance from an entity in the open document via the session dispatcher; undoable.",
    inputSchema: {
      type: "object",
      properties: {
        entity_id: { type: "string" },
        type_id: { type: "string" },
      },
      required: ["entity_id", "type_id"],
    },
  },
  "component.set_field": {
    description:
      "Set one dotted field of a component on an entity in the open document via the session dispatcher; undoable.",
    inputSchema: {
      type: "object",
      properties: {
        entity_id: { type: "string" },
        type_id: { type: "string" },
        field_path: { type: "string" },
        value: {},
      },
      required: ["entity_id", "type_id", "field_path", "value"],
    },
  },
  "component.set_field_multiple": {
    description:
      "Set the same dotted component field on multiple entities in one dispatcher command; undoable as one history entry.",
    inputSchema: {
      type: "object",
      properties: {
        entity_ids: { type: "array", items: { type: "string" } },
        type_id: { type: "string" },
        field_path: { type: "string" },
        value: {},
      },
      required: ["entity_ids", "type_id", "field_path", "value"],
    },
  },
  "component.schemas": {
    description:
      "List component schemas known to the open session (bounded to the first 100 with a total count).",
    inputSchema: { type: "object", properties: {} },
  },
  "scene.undo": {
    description:
      "Undo the last scene operation in the shared session history (same undo as the GUI).",
    inputSchema: { type: "object", properties: {} },
  },
  "playground.run": {
    description:
      "Run one composed playground flow against the open document through the shared Rust core (discover/experiment/publish/preview/apply/reject/annotate/playtest/snapshot steps, same flow JSON as SDK/CLI/MCP). Step failures are reported in the report, never thrown.",
    inputSchema: {
      type: "object",
      properties: { flow: { type: "object" } },
      required: ["flow"],
    },
  },
  "playground.snapshot": {
    description:
      "Get the playground workspace diagnosis for the open document (scene summary, pending proposals, held experiments, annotations, declared NOT_RUN surfaces).",
    inputSchema: { type: "object", properties: {} },
  },
  "build.plan": {
    description:
      "Plan a build of the graphic session locally (TASK-589): ordered scenes, estimate, blocking diagnostics and the revision fingerprint, with identity in the result. Read-only; no host needed; never claims a build ran.",
    inputSchema: {
      type: "object",
      properties: { profile: { type: "string" }, target: { type: "string" } },
    },
  },
  "build.prepare": {
    description:
      "Prepare the downloadable build package for the current session revision (TASK-589). Requires confirm_destination AND confirm_execution as separate authorizations. Produces data only (executed:false): returns the package SHA-256 and the exact native commands; the browser never builds a native executable.",
    inputSchema: {
      type: "object",
      properties: {
        destination: { type: "string" },
        profile: { type: "string" },
        target: { type: "string" },
        start_scene_path: { type: "string" },
        expected_revision: { type: "string" },
        confirm_destination: { type: "boolean" },
        confirm_execution: { type: "boolean" },
      },
      required: ["confirm_destination", "confirm_execution"],
    },
  },
  "build.execute": {
    description:
      "Execute a build on the linked Studio/host (TASK-589; announced only when a host is linked). Requires confirm_destination AND confirm_execution separately plus the expected revision; reports progress via build.status and cancellation via build.cancel; identity (project + revision + host build id) rides the result.",
    inputSchema: {
      type: "object",
      properties: {
        destination: { type: "string" },
        profile: { type: "string" },
        target: { type: "string" },
        start_scene_path: { type: "string" },
        expected_revision: { type: "string" },
        confirm_destination: { type: "boolean" },
        confirm_execution: { type: "boolean" },
      },
      required: ["confirm_destination", "confirm_execution"],
    },
  },
  "build.status": {
    description:
      "Status/progress of a session build operation (TASK-589) by operation_id (default: latest). Identity rides every result; host_connected reports the Studio link state when a host exists.",
    inputSchema: {
      type: "object",
      properties: { operation_id: { type: "string" } },
    },
  },
  "build.cancel": {
    description:
      "Cancel an in-flight session build preparation or host execution (TASK-589) by operation_id (default: latest). Finished operations report cancelled:false with their final phase.",
    inputSchema: {
      type: "object",
      properties: { operation_id: { type: "string" } },
    },
  },
  "build.verify": {
    description:
      "Verify the prepared package still matches the current session revision (TASK-589): re-plans and compares fingerprints; revision_conflict when the project moved after preparation. Native-output verification stays host-side (game.verify).",
    inputSchema: {
      type: "object",
      properties: { operation_id: { type: "string" } },
    },
  },
  // TASK-628 runtime-session tools (host-backed; see module header).
  "runtime.launch": {
    description:
      "Launch a real headless runtime session on the linked Studio host over a scene path (TASK-628): session_id, revision 0 and the initial snapshot ride the result. Without a linked host this answers a typed host_unavailable block and executes nothing — never a simulated session.",
    inputSchema: {
      type: "object",
      properties: { path: { type: "string" } },
      required: ["path"],
    },
  },
  "runtime.inspect": {
    description:
      "Inspect a live host runtime session (TASK-628): session_kind, level, tick_count, revision, call_cost (calls + ticks executed), paused, focus_entity and valid_actions — the shared runtime.inspect shape.",
    inputSchema: {
      type: "object",
      properties: { session_id: { type: "string" } },
      required: ["session_id"],
    },
  },
  "runtime.step": {
    description:
      "Advance a host runtime session by ticks (default 1, max 100000) with an optional held input (TASK-628); expected_revision/idempotency_key guard the mutation. Returns snapshot plus receipt{action, revision, tick_count}.",
    inputSchema: {
      type: "object",
      properties: {
        session_id: { type: "string" },
        ticks: { type: "integer", minimum: 0, maximum: 100000 },
        input: { type: "object" },
        expected_revision: { type: "integer", minimum: 0 },
        idempotency_key: { type: "string" },
      },
      required: ["session_id"],
    },
  },
  "runtime.tape": {
    description:
      "Send one bounded tape (per-tick inputs, max 100000) to a host runtime session in a single call and optionally wait for the first event of wait_for_kind within max_ticks (TASK-628); reports the observed event only, never a victory verdict.",
    inputSchema: {
      type: "object",
      properties: {
        session_id: { type: "string" },
        tape: { type: "array" },
        max_ticks: { type: "integer", minimum: 1 },
        wait_for_kind: { type: "string" },
      },
      required: ["session_id", "tape"],
    },
  },
  "runtime.batch": {
    description:
      "Execute one validated batch of ordinary session operations on the host in Rust in a single call (TASK-628; data only, no caller code, no Node): inspect/step/input/pause/step_once/tape/events/cancel, max 100 ops and 10000 cumulative ticks. Stops at the first op error, on cancel, or over budget; per-op records, cost and the batch receipt ride the result.",
    inputSchema: {
      type: "object",
      properties: {
        session_id: { type: "string" },
        ops: { type: "array" },
      },
      required: ["session_id", "ops"],
    },
  },
  "runtime.cancel": {
    description:
      "Request cancellation of a host runtime session's in-flight advance (TASK-628); the session stays inspectable with revision and focus intact, so the user can stop the agent operation and recover focus.",
    inputSchema: {
      type: "object",
      properties: { session_id: { type: "string" } },
      required: ["session_id"],
    },
  },
  "runtime.close": {
    description:
      "Close a host runtime session (TASK-628); later calls against it fail not_found.",
    inputSchema: {
      type: "object",
      properties: { session_id: { type: "string" } },
      required: ["session_id"],
    },
  },
};
