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
 *   - Writes (entity/component authoring) go through the shared
 *     `applyEntityMutation` lane (TASK-729) over
 *     `EditorGateway.dispatchCommand()` — the same intention
 *     construction, dispatcher, effect verification and Rust
 *     operation log the GUI uses, so a tool edit is visible
 *     immediately and undoable through the same history
 *     (`scene.undo` goes through the gateway's attributed
 *     `undoScene` — the operation's own snapshot/revision/log or
 *     its typed diagnosis, never a re-read afterwards, TASK-509).
 *   - Passports with no graphic-session dispatcher analogue carry
 *     no WebMcp surface and therefore derive no tool (declared in
 *     `surfaces_of`): native filesystem ops (`scene.create` /
 *     `scene.save` / `scene.list` / `scene.rename`), asset-bridge
 *     ops (`instance.*` and the `asset.*` ops outside the TASK-796
 *     lane: `asset.import` / `asset.create` / `asset.list` /
 *     `asset.add_entity`), the remaining logic/animation bridge
 *     ops (the `logic.*` ops outside the TASK-797 lane and the
 *     `anim.*` ops outside the TASK-795 lane) and the ten
 *     remaining rig ops stay on stdio MCP / Code Mode / CLI.
 *   - TASK-794 rig lane: `rig.get`,
 *     `rig.set_instance_bone_rotation` and
 *     `rig.edit_clip_rotation_key` carry the WebMcp surface and run
 *     on the open graphic session through the existing Rust rig
 *     bridge (`get_rig_studio` / `rig_studio_*`) — the same
 *     `RigService` domain as GUI, CLI and MCP. `rig.get` returns a
 *     bounded `RigInfo` summary (no `path`) plus the scene/session
 *     identity and the rig revision; mutations take the rig
 *     revision as `expected_revision` (CAS) and accept the session
 *     token `expected_scene_id` from `rig.get` so an operation
 *     observed in one graphic scene is refused typed
 *     `session_changed` (nothing mutated) if the session moved.
 *     Bridge errors keep their typed code verbatim in
 *     `error.cause` (`revision_conflict` with expected/actual rig
 *     revisions, `unknown_instance`, `invalid_input`, …); the
 *     mutation is accredited only after the result's own delta and
 *     (when requested) snapshot confirm the requested effect, and a
 *     same-revision result surfaces as `effect_no_op`, never as a
 *     confirmed change. Permission tiers are not a WebMCP concept:
 *     the open local session holds full authority and
 *     `required_permission` stays advisory on this surface (MCP
 *     enforces its own `--read-only` gate).
 *   - TASK-796 level lane: `asset.open`,
 *     `asset.create_tile_layer`, `asset.paint_tile` and
 *     `asset.erase_tile` carry the WebMcp surface and run on the
 *     open graphic session through the Rust level bridge
 *     (`level_studio_*` / `get_level_studio` over the existing
 *     `open_scene_asset`) — the same `AssetCommand` domain as the
 *     Map studio, CLI and MCP. `asset.open` resolves the logical
 *     path against the in-session catalog (typed `not_found`
 *     naming the store path, same as MCP), opens it through the
 *     existing OPFS path and returns the focused asset summary
 *     plus its session revision. Mutations take the revision from
 *     `asset.open` as `expected_revision` (CAS: stale -> typed
 *     `revision_conflict`, nothing mutated) and its
 *     `logical_path` as the session identity (another asset
 *     focused -> typed `session_changed`, nothing mutated). Bridge
 *     errors keep their typed code verbatim in `error.cause`
 *     (`not_found`, `already_exists`, `invalid_input`,
 *     `revision_conflict`, `session_changed`, `effect_no_op`, …);
 *     the mutation is accredited only after the envelope's own
 *     delta, effect echo and (when requested) snapshot
 *     (`asset_state`) confirm the requested change, and a
 *     same-revision result surfaces as `effect_no_op`, never as a
 *     confirmed change. Saving stays on the GUI/CLI channel
 *     (`save_scene_asset`): `asset.save` is the remaining
 *     unexecuted operation identified by channel.
 *   - TASK-795 animation lane: `anim.clip_list`,
 *     `anim.clip_upsert`, `anim.assign` and `anim.marker_add`
 *     carry the WebMcp surface and run on the open graphic session
 *     through the Rust animation bridge (`anim_studio_*` /
 *     `get_anim_studio` over the focused `SceneDocument`) — the
 *     same model clip operations as the Inspector Animation
 *     section, CLI and MCP. The open session is the scope (no
 *     `path` argument, as on the rig lane): `anim.clip_list`
 *     returns the scene identity, the document revision and the
 *     full clip definitions. Mutations take that revision as
 *     `expected_revision` (CAS: stale -> typed
 *     `revision_conflict`, nothing mutated) and the scene id as
 *     `expected_scene_id` (another scene focused -> typed
 *     `session_changed`, nothing mutated). Bridge errors keep
 *     their typed code verbatim in `error.cause` (`not_found`,
 *     `invalid_input`, `revision_conflict`, `session_changed`,
 *     `effect_no_op`, …) through the shared
 *     `AnimClipPublicError` projection the native `SceneService`
 *     emits; the mutation is accredited only after the envelope's
 *     own delta, effect echo and (when requested) snapshot
 *     (`scene_state`) confirm the requested change, and a
 *     same-revision result surfaces as `effect_no_op`. Saving
 *     stays on the GUI/CLI channel (`save_scene`):
 *     `anim.clip_remove`, `anim.clip_rename` and
 *     `anim.marker_remove` are the remaining unexecuted
 *     operations identified by channel.
 *   - TASK-797 logic lane: `logic.open`, `logic.validate`,
 *     `logic.apply_command` and `logic.bind` carry the WebMcp
 *     surface and run on the open graphic session through the
 *     Rust logic bridge (`logic_studio_*` / `get_logic_studio`
 *     over the focused graph plus the existing async
 *     `open_logic_graph_asset` OPFS/GUI open path) — the same
 *     model `LogicCommand` apply, validation registry and
 *     `editor.LogicBinding` projection as the Logic Graph
 *     editor, CLI and MCP. `logic.open` resolves the logical
 *     path against the in-session catalog (typed `not_found`
 *     naming the store path, same as MCP), focuses the graph
 *     and returns its summary plus graph and scene revisions.
 *     Mutations take the graph identity (`logical_path` must
 *     name the focused graph, else typed `session_changed`)
 *     and the revision from `logic.open` as `expected_revision`
 *     (CAS: stale -> typed `revision_conflict`, nothing
 *     mutated); `logic.bind` additionally takes the scene
 *     identity (`expected_scene_id`) and writes the binding
 *     under the scene revision CAS. Bridge errors keep their
 *     typed code verbatim in `error.cause` (`not_found`,
 *     `already_exists`, `invalid_input`, `revision_conflict`,
 *     `session_changed`, `effect_no_op`, …) — the same shared
 *     `LogicPublicError` objects CLI/MCP return; the mutation
 *     is accredited only after the envelope's own delta, effect
 *     echo and (when requested) snapshot confirm the requested
 *     change, and a same-revision result surfaces as
 *     `effect_no_op`, never as a confirmed change. The
 *     remaining `logic.*` ops stay on the GUI/CLI/MCP channels.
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
 * local session. The TASK-796 level, TASK-795 animation and
 * TASK-797 logic mutations are external-write passports on this
 * surface;
 * `required_permission` remains advisory on WebMCP (the open
 * local session holds full authority) and is enforced where the
 * surface declares it (MCP `--read-only` refuses external-write
 * tools).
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
  type CustodyStatus,
  type DispatchResult,
  type ReadResult,
  type SceneObservation,
  type UndoRedoResult,
} from "./EditorGateway";
import {
  applyEntityMutation,
  type EntityMutationIntent,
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
   * TASK-729: optional TASK-505 custody probe forwarded to the
   * shared application lane, which blocks known-pending edits
   * before dispatch exactly like the GUI controller lane.
   */
  getPendingCustodyStatus?: () => Promise<ReadResult<CustodyStatus>>;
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
    // TASK-794 rig studio bridge (graphic session, Rust domain):
    // read the active scene's rig state; mutate an instance bone
    // rotation or a clip rotation key through the same service
    // GUI/CLI/MCP run. Real exports return JSON strings; fakes
    // may return objects — both are handled.
    get_rig_studio?: () => Promise<unknown> | unknown;
    rig_studio_set_instance_bone_rotation?: (
      instanceId: string,
      bone: string,
      rotationRad: number,
      snapRad: number,
      expectedRevision?: string | null,
      includeSnapshot?: boolean,
    ) => Promise<unknown> | unknown;
    rig_studio_edit_key?: (
      clipName: string,
      bone: string,
      keyIndex: number,
      rotationRad: number,
      expectedRevision?: string | null,
      includeSnapshot?: boolean,
    ) => Promise<unknown> | unknown;
    // TASK-810: canonical entity creation templates resolved in
    // Rust (JSON array string, or already-parsed array).
    entity_create_templates?: () => Promise<unknown> | unknown;
    // TASK-796 guarded level lane (graphic session, Rust domain):
    // JSON-envelope reads/mutations over the focused Scene Asset plus
    // the existing async `open_scene_asset` OPFS/GUI open path. Real
    // exports return JSON strings; fakes may return objects — both are
    // handled.
    open_scene_asset?: (assetId: string) => Promise<unknown> | unknown;
    get_level_studio?: () => Promise<unknown> | unknown;
    level_studio_open_target?: (
      logicalPath: string,
    ) => Promise<unknown> | unknown;
    level_studio_create_tile_layer?: (
      assetRef: string,
      layerId: string,
      name: string,
      tilesetId: string,
      gridWidth?: number | null,
      gridHeight?: number | null,
      expectedRevision?: string | null,
      includeSnapshot?: boolean,
    ) => Promise<unknown> | unknown;
    level_studio_paint_tile?: (
      assetRef: string,
      layerId: string,
      x: number,
      y: number,
      tilesetId: string,
      localIndex: number,
      expectedRevision?: string | null,
      includeSnapshot?: boolean,
    ) => Promise<unknown> | unknown;
    level_studio_erase_tile?: (
      assetRef: string,
      layerId: string,
      x: number,
      y: number,
      expectedRevision?: string | null,
      includeSnapshot?: boolean,
    ) => Promise<unknown> | unknown;
    // TASK-795 guarded animation lane (graphic session, Rust
    // domain): JSON-envelope reads/mutations over the focused
    // SceneDocument. Real exports return JSON strings; fakes may
    // return objects — both are handled.
    get_anim_studio?: () => Promise<unknown> | unknown;
    anim_studio_upsert_clip?: (
      clipJson: string,
      expectedSceneId?: string | null,
      expectedRevision?: string | null,
      includeSnapshot?: boolean,
    ) => Promise<unknown> | unknown;
    anim_studio_marker_add?: (
      clipName: string,
      markerName: string,
      elapsedMs: number,
      expectedSceneId?: string | null,
      expectedRevision?: string | null,
      includeSnapshot?: boolean,
    ) => Promise<unknown> | unknown;
    anim_studio_assign?: (
      entityId: string,
      clipName: string,
      autoPlay: boolean,
      expectedSceneId?: string | null,
      expectedRevision?: string | null,
      includeSnapshot?: boolean,
    ) => Promise<unknown> | unknown;
    // TASK-797 guarded logic lane (graphic session, Rust domain):
    // JSON-envelope reads/mutations over the focused logic graph
    // plus the focused scene, and the existing async
    // `open_logic_graph_asset` OPFS/GUI open path. Real exports
    // return JSON strings; fakes may return objects — both are
    // handled.
    open_logic_graph_asset?: (assetId: string) => Promise<unknown> | unknown;
    get_logic_studio?: () => Promise<unknown> | unknown;
    logic_studio_open_target?: (
      logicalPath: string,
    ) => Promise<unknown> | unknown;
    logic_studio_apply_command?: (
      logicalPath: string,
      commandJson: string,
      expectedRevision?: string | null,
      includeSnapshot?: boolean,
    ) => Promise<unknown> | unknown;
    logic_studio_validate?: (logicalPath: string) => Promise<unknown> | unknown;
    logic_studio_bind?: (
      entityId: string,
      logicalPath: string,
      expectedSceneId?: string | null,
      expectedRevision?: string | null,
      includeSnapshot?: boolean,
    ) => Promise<unknown> | unknown;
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
/** TASK-794 rig reads/writes: malformed bridge payload (never ok). */
const MALFORMED_RIG_RESULT_CODE = "malformed_rig_result";
/** TASK-796 level reads/writes: malformed bridge payload (never ok). */
const MALFORMED_LEVEL_RESULT_CODE = "malformed_level_result";
/** TASK-795 anim reads/writes: malformed bridge payload (never ok). */
const MALFORMED_ANIM_RESULT_CODE = "malformed_anim_result";
/** TASK-797 logic reads/writes: malformed bridge payload (never ok). */
const MALFORMED_LOGIC_RESULT_CODE = "malformed_logic_result";
/** TASK-794 rig writes: the graphic session changed under the caller. */
const SESSION_CHANGED_CODE = "session_changed";
const STORE_TYPED_CAUSES: ReadonlySet<string> = new Set([
  EXPORT_NOT_AVAILABLE_CODE,
  MALFORMED_DISPATCH_RESULT_CODE,
  // TASK-794: rig bridge payload that cannot be accredited.
  MALFORMED_RIG_RESULT_CODE,
  // TASK-796: level bridge payload that cannot be accredited.
  MALFORMED_LEVEL_RESULT_CODE,
  // TASK-795: anim bridge payload that cannot be accredited.
  MALFORMED_ANIM_RESULT_CODE,
  // TASK-797: logic bridge payload that cannot be accredited.
  MALFORMED_LOGIC_RESULT_CODE,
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

/** Required finite number argument (TASK-794 rig tools). */
function argFiniteNumber(args: Record<string, unknown>, key: string): number {
  const value = args[key];
  if (typeof value === "number" && Number.isFinite(value)) return value;
  throw invalidInput(`argument \`${key}\` must be a finite number`);
}

/** Optional finite number argument; present-but-wrong-type is invalid input. */
function argOptFiniteNumber(
  args: Record<string, unknown>,
  key: string,
): number | undefined {
  const value = args[key];
  if (value === undefined || value === null) return undefined;
  if (typeof value === "number" && Number.isFinite(value)) return value;
  throw invalidInput(`argument \`${key}\` must be a finite number`);
}

/** Optional boolean argument; present-but-wrong-type is invalid input. */
function argOptBoolean(
  args: Record<string, unknown>,
  key: string,
): boolean | undefined {
  const value = args[key];
  if (value === undefined || value === null) return undefined;
  if (typeof value === "boolean") return value;
  throw invalidInput(`argument \`${key}\` must be a boolean`);
}

/** Required non-negative integer argument (clip key index). */
function argKeyIndex(args: Record<string, unknown>, key: string): number {
  return argUint(args, key);
}

/** Required non-negative integer argument (u32 range). */
function argUint(args: Record<string, unknown>, key: string): number {
  const value = args[key];
  if (
    typeof value === "number" &&
    Number.isInteger(value) &&
    value >= 0 &&
    value <= 0xffffffff
  ) {
    return value;
  }
  throw invalidInput(`argument \`${key}\` must be a non-negative integer`);
}

/** Optional non-negative integer argument (u32 range). */
function argOptUint(
  args: Record<string, unknown>,
  key: string,
): number | undefined {
  const value = args[key];
  if (value === undefined || value === null) return undefined;
  return argUint(args, key);
}

/** Required signed 32-bit integer argument (tile coordinates). */
function argInt(args: Record<string, unknown>, key: string): number {
  const value = args[key];
  if (
    typeof value === "number" &&
    Number.isInteger(value) &&
    value >= -2147483648 &&
    value <= 2147483647
  ) {
    return value;
  }
  throw invalidInput(`argument \`${key}\` must be an integer`);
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

/** TASK-794: plain-object guard (arrays/null are not records). */
function isRecord(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

/** TASK-794: keep only object entries from an untrusted array field. */
function recordList(value: unknown): Record<string, unknown>[] {
  return Array.isArray(value)
    ? value.filter((entry): entry is Record<string, unknown> => isRecord(entry))
    : [];
}

/** TASK-794: f32-aware comparison for rotation values echoed by Rust. */
function numbersClose(actual: unknown, expected: number): boolean {
  if (typeof actual !== "number" || !Number.isFinite(actual)) return false;
  const tolerance = Math.max(1e-4, Math.abs(expected) * 1e-5);
  return Math.abs(actual - expected) <= tolerance;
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

  /**
   * TASK-729: map a non-usable observation onto this surface's
   * typed errors (TASK-498 wordings preserved verbatim) — shared
   * by the read lane (`openDocument`) and the mutation lane's
   * `observation_failed` applications, which dispatch nothing.
   */
  function throwForObservation(observation: SceneObservation): never {
    if (observation.status === "ok") {
      throw notFound("no scene document is open in the graphic session");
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

  async function openDocument(): Promise<{
    doc: SessionDocument;
    revision: string | null;
  }> {
    // TASK-498: ONE coherent observation — the snapshot and its
    // revision are the pair the gateway captured together; never
    // recompose them from separate reads a mutation could split.
    const observation = await deps.gateway.observeSceneSnapshot();
    if (
      observation.status === "ok" &&
      observation.snapshot !== null &&
      observation.snapshot !== undefined
    ) {
      const doc = asDocument(observation.snapshot);
      if (!doc) {
        throw storeError(
          "scene snapshot is not a valid scene document",
          "malformed_document",
        );
      }
      return { doc, revision: observation.revision };
    }
    return throwForObservation(observation);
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
   * TASK-508 dispatch gate, TASK-729 shared application: ONE
   * `applyEntityMutation` call observes the coherent pre-state,
   * builds the shared envelope (authorship `agent:webmcp`), runs
   * exactly one dispatch and confirms the requested EFFECT in
   * the result's own snapshot before accrediting anything.
   * Construction and confirmation rules live only in the shared
   * service; this function is presentation only — it maps the
   * verified application onto the preserved tool envelope and
   * error codes. A malformed, unconfirmed, indeterminate or
   * no-op outcome throws its typed cause — never `ok: true`.
   */
  async function dispatch(
    tool: string,
    intent: EntityMutationIntent,
  ): Promise<Record<string, unknown>> {
    const application = await applyEntityMutation(deps.gateway, intent, {
      authorship: "agent:webmcp",
      timestamp: now(),
    });
    if (application.status === "observation_failed") {
      // Nothing was dispatched (TASK-729): the observation lane
      // keeps its TASK-498 typed errors verbatim.
      throwForObservation(application.observation);
    }
    if (application.status === "custody_pending") {
      throw typedToolError(application.code, application.cause);
    }
    const { outcome, result } = application;
    if (outcome.kind === "malformed") {
      throw typedToolError(MALFORMED_DISPATCH_RESULT_CODE, outcome.cause);
    }
    if (outcome.kind === "error") {
      if (outcome.unavailable) {
        throw storeError(outcome.cause, EXPORT_NOT_AVAILABLE_CODE);
      }
      // TASK-498: an explicit typed code is authoritative — keep
      // it verbatim as `error.cause` and derive the compatible
      // public code from it, never from the message text. Text
      // mapping survives only for legacy code-less rejections.
      throw outcome.code
        ? typedToolError(outcome.code, outcome.cause)
        : new ToolError(dispatchErrorCode(outcome.cause), outcome.cause);
    }
    if (outcome.kind === "unconfirmed") {
      throw typedToolError(EFFECT_UNCONFIRMED_CODE, outcome.cause);
    }
    if (outcome.kind === "indeterminate") {
      throw typedToolError(EFFECT_INDETERMINATE_CODE, outcome.cause);
    }
    if (outcome.kind === "no_op") {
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
          note: "every build result carries identity {project_name, project_version, revision}",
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

  /**
   * Read the canonical entity creation templates from the Rust
   * export (TASK-810). Composition and schema defaults live in the
   * engine: this adapter copies no defaults and inspects no sample
   * entity.
   */
  async function readEntityTemplates(): Promise<unknown[]> {
    const listTemplates = deps.gateway.bridge?.entity_create_templates;
    if (!listTemplates) {
      throw storeError(
        "entity templates export not available on the session bridge",
        EXPORT_NOT_AVAILABLE_CODE,
      );
    }
    let raw: unknown;
    try {
      raw = await listTemplates();
    } catch (error) {
      throw storeError(error instanceof Error ? error.message : String(error));
    }
    let parsed: unknown = raw;
    if (typeof raw === "string") {
      try {
        parsed = JSON.parse(raw);
      } catch {
        throw storeError("entity templates list is not valid JSON");
      }
    }
    if (!Array.isArray(parsed)) {
      throw storeError("entity templates list has no templates array");
    }
    return parsed;
  }

  /** Resolve one canonical template by id, or `invalid_input`. */
  async function resolveEntityTemplate(
    templateId: string,
  ): Promise<{ id: string; components: unknown[] }> {
    const templates = await readEntityTemplates();
    const template = templates.find(
      (candidate): candidate is { id?: unknown; components?: unknown } =>
        candidate !== null &&
        typeof candidate === "object" &&
        (candidate as { id?: unknown }).id === templateId,
    );
    if (!template) {
      throw invalidInput(`unknown entity template: ${templateId}`);
    }
    if (!Array.isArray(template.components)) {
      throw storeError(`entity template ${templateId} has no components array`);
    }
    return { id: templateId, components: template.components };
  }

  async function entityTemplates(): Promise<Record<string, unknown>> {
    const templates = await readEntityTemplates();
    return {
      ok: true,
      tool: "entity.templates",
      total: templates.length,
      templates,
    };
  }

  async function entityCreate(
    args: Record<string, unknown>,
  ): Promise<Record<string, unknown>> {
    const name = argString(args, "name");
    const templateId = argOptString(args, "template");
    let components: unknown = [];
    if (templateId !== undefined) {
      if (args.components !== undefined && args.components !== null) {
        throw invalidInput(
          "arguments `template` and `components` are mutually exclusive",
        );
      }
      components = (await resolveEntityTemplate(templateId)).components;
    } else if (args.components !== undefined && args.components !== null) {
      if (!Array.isArray(args.components)) {
        throw invalidInput("argument `components` must be an array");
      }
      components = args.components;
    }
    const entityId = generateEntityId();
    const payload = await dispatch("entity.create", {
      kind: "create",
      entityId,
      name,
      components,
    });
    return { ...payload, entity_id: entityId, name };
  }

  async function entityRename(
    args: Record<string, unknown>,
  ): Promise<Record<string, unknown>> {
    const entityId = argString(args, "entity_id");
    const newName = argString(args, "new_name");
    const payload = await dispatch("entity.rename", {
      kind: "rename",
      entityId,
      newName,
    });
    return { ...payload, entity_id: entityId };
  }

  async function entityDelete(
    args: Record<string, unknown>,
  ): Promise<Record<string, unknown>> {
    const entityId = argString(args, "entity_id");
    const payload = await dispatch("entity.delete", {
      kind: "delete",
      entityIds: [entityId],
    });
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
    const payload = await dispatch("entity.reparent", {
      kind: "reparent",
      entityId,
      newParentId: newParent ? newParent : null,
    });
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
    const payload = await dispatch("component.add", {
      kind: "addComponent",
      entityId,
      typeId,
      values: values as Record<string, unknown>,
    });
    return { ...payload, entity_id: entityId, type_id: typeId };
  }

  async function componentRemove(
    args: Record<string, unknown>,
  ): Promise<Record<string, unknown>> {
    const entityId = argString(args, "entity_id");
    const typeId = argString(args, "type_id");
    const payload = await dispatch("component.remove", {
      kind: "removeComponent",
      entityId,
      typeId,
    });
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
    const payload = await dispatch("component.set_field", {
      kind: "setField",
      entityId,
      typeId,
      fieldPath,
      value: args.value,
    });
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
    const payload = await dispatch("component.set_field_multiple", {
      kind: "setFieldMultiple",
      entityIds: entityIds as string[],
      typeId,
      fieldPath,
      value: args.value,
    });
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

  // ── TASK-794 rig lane (open graphic session, Rust RigService) ──────
  // The three rig tools derive from their passports' WebMcp surface
  // and execute through the WASM rig bridge the GUI panel uses. The
  // adapter reimplements no rig logic: it validates argument shapes,
  // guards the session token (`expected_scene_id`) before mutating,
  // forwards the rig revision CAS (`expected_revision`) unchanged and
  // accredits a mutation only when the bridge's own delta (and the
  // snapshot when requested) confirms the requested effect. Bridge
  // errors keep their typed code verbatim in `error.cause`.

  function rejectRigPath(tool: string, args: Record<string, unknown>): void {
    const path = argOptString(args, "path");
    if (path !== undefined) {
      throw invalidInput(
        `the graphic-session \`${tool}\` has no \`path\` argument; it operates on the open session`,
      );
    }
  }

  function rigBridge(tool: string) {
    const bridge = deps.gateway.bridge;
    if (!bridge) {
      throw storeError(
        `rig studio bridge not available on this gateway (${tool})`,
        EXPORT_NOT_AVAILABLE_CODE,
      );
    }
    return bridge;
  }

  function decodeRigResult(raw: unknown): Record<string, unknown> {
    let value: unknown = raw;
    if (typeof raw === "string") {
      try {
        value = JSON.parse(raw);
      } catch {
        throw storeError(
          "rig studio bridge returned non-JSON output",
          MALFORMED_RIG_RESULT_CODE,
        );
      }
    }
    if (!isRecord(value)) {
      throw storeError(
        "rig studio bridge returned a malformed result",
        MALFORMED_RIG_RESULT_CODE,
      );
    }
    return value;
  }

  function typedRigError(error: unknown): ToolError {
    if (!isRecord(error)) {
      return storeError(
        "rig studio bridge failure carries no typed error",
        MALFORMED_RIG_RESULT_CODE,
      );
    }
    const code = error.code;
    const message = error.message;
    if (
      typeof code !== "string" ||
      code.length === 0 ||
      typeof message !== "string"
    ) {
      return storeError(
        "rig studio bridge failure carries a malformed typed error",
        MALFORMED_RIG_RESULT_CODE,
      );
    }
    const extra: Record<string, unknown> = { cause: code };
    for (const [key, value] of Object.entries(error)) {
      if (key !== "code" && key !== "message") extra[key] = value;
    }
    return new ToolError(publicCodeForTypedCause(code), message, extra);
  }

  /** Bounded `RigInfo` summary (no `path`): ids and counts only. */
  function rigSummary(
    state: Record<string, unknown>,
    rigRevision: string,
  ): Record<string, unknown> {
    const definitions = recordList(state.definitions);
    const instances = recordList(state.instances);
    const selectedInstanceId =
      typeof state.selected_instance === "string"
        ? state.selected_instance
        : null;
    const selectedInstance =
      instances.find((instance) => instance.id === selectedInstanceId) ?? null;
    const definitionId =
      selectedInstance && typeof selectedInstance.definition_id === "string"
        ? selectedInstance.definition_id
        : null;
    const definition = definitionId
      ? (definitions.find((candidate) => candidate.id === definitionId) ?? null)
      : null;
    const skeleton = isRecord(definition?.skeleton)
      ? definition.skeleton
      : isRecord(state.skeleton)
        ? state.skeleton
        : {};
    const slotRig = isRecord(definition?.slot_rig)
      ? definition.slot_rig
      : isRecord(state.slot_rig)
        ? state.slot_rig
        : {};
    const bones = Array.isArray(skeleton.bones) ? skeleton.bones : [];
    const skins = recordList(slotRig.skins)
      .map((skin) => skin.id)
      .filter((id): id is string => typeof id === "string");
    const clips = selectedInstance
      ? recordList(selectedInstance.clips)
      : recordList(state.clips);
    const clipNames = clips
      .map((clip) => clip.name)
      .filter((name): name is string => typeof name === "string");
    const activeSkin = selectedInstance
      ? selectedInstance.active_skin
      : state.active_skin;
    const activeClip = selectedInstance
      ? selectedInstance.active_clip
      : state.active_clip;
    return {
      rig_revision: rigRevision,
      bone_count: bones.length,
      skin_ids: skins,
      active_skin: typeof activeSkin === "string" ? activeSkin : null,
      clip_names: clipNames,
      active_clip: typeof activeClip === "string" ? activeClip : null,
      definition_ids: definitions
        .map((entry) => entry.id)
        .filter((id): id is string => typeof id === "string"),
      instance_ids: instances
        .map((entry) => entry.id)
        .filter((id): id is string => typeof id === "string"),
      selected_instance: selectedInstanceId,
    };
  }

  async function readRigState(tool: string): Promise<{
    state: Record<string, unknown> | null;
    rigRevision: string | null;
  }> {
    const bridge = rigBridge(tool);
    if (typeof bridge.get_rig_studio !== "function") {
      throw storeError(
        `rig studio read not available on this gateway (${tool})`,
        EXPORT_NOT_AVAILABLE_CODE,
      );
    }
    const result = decodeRigResult(bridge.get_rig_studio());
    if (typeof result.ok !== "boolean") {
      throw storeError(
        "rig studio read result has no `ok` flag",
        MALFORMED_RIG_RESULT_CODE,
      );
    }
    if (!result.ok) throw typedRigError(result.error);
    const rawState = result.state;
    const rawRevision = result.revision;
    if (rawState === null || rawState === undefined) {
      if (rawRevision !== null && rawRevision !== undefined) {
        throw storeError(
          "rig studio read result carries a revision without state",
          MALFORMED_RIG_RESULT_CODE,
        );
      }
      return { state: null, rigRevision: null };
    }
    if (
      !isRecord(rawState) ||
      typeof rawRevision !== "string" ||
      rawRevision.length === 0
    ) {
      throw storeError(
        "rig studio read result is malformed (state/revision)",
        MALFORMED_RIG_RESULT_CODE,
      );
    }
    return { state: rawState, rigRevision: rawRevision };
  }

  async function rigGet(
    args: Record<string, unknown>,
  ): Promise<Record<string, unknown>> {
    rejectRigPath("rig.get", args);
    const { doc, revision } = await openDocument();
    const { state, rigRevision } = await readRigState("rig.get");
    return {
      ok: true,
      tool: "rig.get",
      ...sceneSummary(doc, revision),
      rig_revision: rigRevision,
      rig: state
        ? rigSummary(state, rigRevision as string)
        : {
            rig_revision: null,
            bone_count: 0,
            skin_ids: [],
            active_skin: null,
            clip_names: [],
            active_clip: null,
            definition_ids: [],
            instance_ids: [],
            selected_instance: null,
          },
    };
  }

  interface RigMutationGuards {
    expectedRevision: string | undefined;
    includeSnapshot: boolean;
  }

  async function runRigMutation(
    tool: string,
    args: Record<string, unknown>,
    execute: (
      bridge: NonNullable<WebMcpGatewayLike["bridge"]>,
      guards: RigMutationGuards,
    ) => unknown | Promise<unknown>,
    verifySnapshot?: (state: Record<string, unknown>) => string | null,
  ): Promise<Record<string, unknown>> {
    rejectRigPath(tool, args);
    const expectedRevision = argOptString(args, "expected_revision");
    const expectedSceneId = argOptString(args, "expected_scene_id");
    if (expectedSceneId !== undefined && expectedSceneId.length === 0) {
      throw invalidInput(
        "argument `expected_scene_id` must be a non-empty string",
      );
    }
    const includeSnapshot = argOptBoolean(args, "include_snapshot") ?? false;
    // Observe the open graphic session first: the session token from
    // `rig.get` names the scene the caller observed. A mismatch
    // refuses before touching the bridge, so nothing in the new
    // session is mutated.
    const { doc } = await openDocument();
    if (expectedSceneId !== undefined && doc.scene_id !== expectedSceneId) {
      throw new ToolError(
        publicCodeForTypedCause(SESSION_CHANGED_CODE),
        `graphic session changed: expected scene ${expectedSceneId}, actual ${doc.scene_id}; nothing was mutated`,
        {
          cause: SESSION_CHANGED_CODE,
          expected_scene_id: expectedSceneId,
          actual_scene_id: doc.scene_id,
        },
      );
    }
    const bridge = rigBridge(tool);
    const result = decodeRigResult(
      await execute(bridge, { expectedRevision, includeSnapshot }),
    );
    if (typeof result.ok !== "boolean") {
      throw storeError(
        "rig bridge result has no `ok` flag",
        MALFORMED_RIG_RESULT_CODE,
      );
    }
    if (!result.ok) throw typedRigError(result.error);
    const rigRevision = result.revision;
    if (typeof rigRevision !== "string" || rigRevision.length === 0) {
      throw storeError(
        "rig bridge success carries no rig revision",
        MALFORMED_RIG_RESULT_CODE,
      );
    }
    const delta = result.delta;
    if (!isRecord(delta)) {
      throw storeError(
        "rig bridge success carries no delta",
        MALFORMED_RIG_RESULT_CODE,
      );
    }
    const beforeRevision = delta.before_revision;
    const afterRevision = delta.after_revision;
    const changed = delta.changed;
    if (
      (beforeRevision !== null && typeof beforeRevision !== "string") ||
      typeof afterRevision !== "string" ||
      !Array.isArray(changed) ||
      !changed.every((section) => typeof section === "string")
    ) {
      throw storeError(
        "rig bridge delta is malformed",
        MALFORMED_RIG_RESULT_CODE,
      );
    }
    if (afterRevision !== rigRevision) {
      throw storeError(
        "rig bridge revision diverges from delta.after_revision",
        MALFORMED_RIG_RESULT_CODE,
      );
    }
    if (expectedRevision !== undefined) {
      const expectedBefore = expectedRevision === "" ? null : expectedRevision;
      if (beforeRevision !== expectedBefore) {
        throw storeError(
          "rig bridge delta.before_revision diverges from the requested expected_revision",
          MALFORMED_RIG_RESULT_CODE,
        );
      }
    }
    if (beforeRevision !== null && beforeRevision === afterRevision) {
      throw typedToolError(
        EFFECT_NO_OP_CODE,
        `rig ${tool} made no change: the requested state already held`,
      );
    }
    const responseMode = result.response_mode;
    if (
      responseMode !== undefined &&
      responseMode !== "delta" &&
      responseMode !== "snapshot"
    ) {
      throw storeError(
        "rig bridge response_mode is malformed",
        MALFORMED_RIG_RESULT_CODE,
      );
    }
    let state: Record<string, unknown> | null = null;
    if (includeSnapshot) {
      if (responseMode !== "snapshot" || !isRecord(result.state)) {
        throw storeError(
          "rig bridge snapshot was requested but the full state is missing",
          MALFORMED_RIG_RESULT_CODE,
        );
      }
      state = result.state;
    } else if (responseMode === "snapshot" && isRecord(result.state)) {
      state = result.state;
    }
    if (state !== null && verifySnapshot) {
      const mismatch = verifySnapshot(state);
      if (mismatch) {
        throw typedToolError(EFFECT_UNCONFIRMED_CODE, mismatch);
      }
    }
    const payload: Record<string, unknown> = {
      ok: true,
      tool,
      scene_id: doc.scene_id,
      rig_revision: rigRevision,
      delta: {
        before_revision: beforeRevision,
        after_revision: afterRevision,
        changed: [...changed],
      },
      response_mode: responseMode ?? (includeSnapshot ? "snapshot" : "delta"),
    };
    if (state !== null) payload.rig_state = state;
    if (result.ik !== undefined) payload.ik = result.ik;
    return payload;
  }

  async function rigSetInstanceBoneRotation(
    args: Record<string, unknown>,
  ): Promise<Record<string, unknown>> {
    const instanceId = argString(args, "instance_id");
    const bone = argString(args, "bone");
    const rotationRad = argFiniteNumber(args, "rotation_rad");
    const snapRad = argOptFiniteNumber(args, "snap_rad") ?? 0;
    const snapped =
      snapRad > 0 ? Math.round(rotationRad / snapRad) * snapRad : rotationRad;
    return runRigMutation(
      "rig.set_instance_bone_rotation",
      args,
      (bridge, guards) => {
        if (
          typeof bridge.rig_studio_set_instance_bone_rotation !== "function"
        ) {
          throw storeError(
            "rig studio mutation not available on this gateway (rig_studio_set_instance_bone_rotation)",
            EXPORT_NOT_AVAILABLE_CODE,
          );
        }
        return bridge.rig_studio_set_instance_bone_rotation(
          instanceId,
          bone,
          rotationRad,
          snapRad,
          guards.expectedRevision ?? null,
          guards.includeSnapshot,
        );
      },
      (state) => {
        const instances = recordList(state.instances);
        const instance = instances.find(
          (candidate) => candidate.id === instanceId,
        );
        if (!instance && instances.length > 0) {
          return `rig result snapshot has no instance '${instanceId}'`;
        }
        const poseSource = instance
          ? isRecord(instance.pose)
            ? instance.pose
            : {}
          : isRecord(state.pose)
            ? state.pose
            : {};
        const overrides = isRecord(poseSource.overrides)
          ? poseSource.overrides
          : {};
        const override = isRecord(overrides[bone]) ? overrides[bone] : {};
        if (!numbersClose(override.rotation_rad, snapped)) {
          return `rig result snapshot does not show rotation ${snapped} on instance '${instanceId}' bone '${bone}'`;
        }
        return null;
      },
    );
  }

  async function rigEditClipRotationKey(
    args: Record<string, unknown>,
  ): Promise<Record<string, unknown>> {
    const clipName = argString(args, "clip_name");
    const bone = argString(args, "bone");
    const keyIndex = argKeyIndex(args, "key_index");
    const rotationRad = argFiniteNumber(args, "rotation_rad");
    return runRigMutation(
      "rig.edit_clip_rotation_key",
      args,
      (bridge, guards) => {
        if (typeof bridge.rig_studio_edit_key !== "function") {
          throw storeError(
            "rig studio mutation not available on this gateway (rig_studio_edit_key)",
            EXPORT_NOT_AVAILABLE_CODE,
          );
        }
        return bridge.rig_studio_edit_key(
          clipName,
          bone,
          keyIndex,
          rotationRad,
          guards.expectedRevision ?? null,
          guards.includeSnapshot,
        );
      },
      (state) => {
        const instances = recordList(state.instances);
        const selectedId =
          typeof state.selected_instance === "string"
            ? state.selected_instance
            : null;
        const selected =
          instances.find((candidate) => candidate.id === selectedId) ?? null;
        const clips = selected
          ? recordList(selected.clips)
          : recordList(state.clips);
        const clip = clips.find((candidate) => candidate.name === clipName);
        if (!clip) {
          return `rig result snapshot has no clip '${clipName}' on the selected instance`;
        }
        const track = recordList(clip.tracks).find(
          (candidate) => candidate.bone === bone,
        );
        if (!track) {
          return `rig result snapshot clip '${clipName}' has no track for bone '${bone}'`;
        }
        const key = recordList(track.rotation)[keyIndex];
        if (!key) {
          return `rig result snapshot clip '${clipName}' bone '${bone}' has no rotation key ${keyIndex}`;
        }
        if (!numbersClose(key.rotation_rad, rotationRad)) {
          return `rig result snapshot clip '${clipName}' bone '${bone}' rotation key ${keyIndex} does not show the requested value`;
        }
        return null;
      },
    );
  }

  // ── TASK-796 guarded level lane (open graphic session, Rust domain) ────
  // The four level tools derive from their passports' WebMcp surface
  // and execute over the focused Scene Asset through the WASM level
  // bridge the Map studio uses. The adapter reimplements no level
  // logic: Rust resolves the catalog target, applies the shared
  // `AssetCommand` on the focused document, records the operation log
  // and answers a JSON envelope with its own delta (and `state` when
  // requested). The adapter validates argument shapes, forwards the
  // revision CAS token (`expected_revision`) and accredits a mutation
  // only when the bridge envelope's own delta, effect echo and (when
  // present) snapshot confirm the requested effect. Bridge errors keep
  // their typed code verbatim in `error.cause` (`not_found`,
  // `revision_conflict`, `session_changed`, `already_exists`,
  // `invalid_input`, `effect_no_op`, …) — the same objects CLI/MCP
  // return for the same domain rejection.

  function levelBridge(tool: string) {
    const bridge = deps.gateway.bridge;
    if (!bridge) {
      throw storeError(
        `level bridge not available on this gateway (${tool})`,
        EXPORT_NOT_AVAILABLE_CODE,
      );
    }
    return bridge;
  }

  function decodeLevelResult(raw: unknown): Record<string, unknown> {
    let value: unknown = raw;
    if (typeof raw === "string") {
      try {
        value = JSON.parse(raw);
      } catch {
        throw storeError(
          "level bridge returned non-JSON output",
          MALFORMED_LEVEL_RESULT_CODE,
        );
      }
    }
    if (!isRecord(value)) {
      throw storeError(
        "level bridge returned a malformed result",
        MALFORMED_LEVEL_RESULT_CODE,
      );
    }
    return value;
  }

  function typedLevelError(error: unknown): ToolError {
    if (!isRecord(error)) {
      return storeError(
        "level bridge failure carries no typed error",
        MALFORMED_LEVEL_RESULT_CODE,
      );
    }
    const code = error.code;
    const message = error.message;
    if (
      typeof code !== "string" ||
      code.length === 0 ||
      typeof message !== "string"
    ) {
      return storeError(
        "level bridge failure carries a malformed typed error",
        MALFORMED_LEVEL_RESULT_CODE,
      );
    }
    const extra: Record<string, unknown> = { cause: code };
    for (const [key, value] of Object.entries(error)) {
      if (key !== "code" && key !== "message") extra[key] = value;
    }
    return new ToolError(publicCodeForTypedCause(code), message, extra);
  }

  /** Focused asset summary + its session revision (or explicit nulls). */
  async function readLevelSession(tool: string): Promise<{
    asset: Record<string, unknown> | null;
    levelRevision: string | null;
  }> {
    const bridge = levelBridge(tool);
    if (typeof bridge.get_level_studio !== "function") {
      throw storeError(
        `level studio read not available on this gateway (${tool})`,
        EXPORT_NOT_AVAILABLE_CODE,
      );
    }
    const result = decodeLevelResult(await bridge.get_level_studio());
    if (typeof result.ok !== "boolean") {
      throw storeError(
        "level studio read result has no `ok` flag",
        MALFORMED_LEVEL_RESULT_CODE,
      );
    }
    if (!result.ok) throw typedLevelError(result.error);
    const rawAsset = result.asset;
    const rawRevision = result.revision;
    if (rawAsset === null || rawAsset === undefined) {
      if (rawRevision !== null && rawRevision !== undefined) {
        throw storeError(
          "level studio read result carries a revision without an asset",
          MALFORMED_LEVEL_RESULT_CODE,
        );
      }
      return { asset: null, levelRevision: null };
    }
    if (
      !isRecord(rawAsset) ||
      typeof rawAsset.asset_id !== "string" ||
      typeof rawAsset.logical_path !== "string" ||
      typeof rawRevision !== "string" ||
      rawRevision.length === 0
    ) {
      throw storeError(
        "level studio read result is malformed (asset/revision)",
        MALFORMED_LEVEL_RESULT_CODE,
      );
    }
    return { asset: rawAsset, levelRevision: rawRevision };
  }

  async function assetOpen(
    args: Record<string, unknown>,
  ): Promise<Record<string, unknown>> {
    const logicalPath = argString(args, "logical_path");
    const bridge = levelBridge("asset.open");
    if (typeof bridge.level_studio_open_target !== "function") {
      throw storeError(
        "level studio target lookup not available on this gateway (asset.open)",
        EXPORT_NOT_AVAILABLE_CODE,
      );
    }
    if (typeof bridge.open_scene_asset !== "function") {
      throw storeError(
        "asset open not available on this gateway (asset.open)",
        EXPORT_NOT_AVAILABLE_CODE,
      );
    }
    const targetEnvelope = decodeLevelResult(
      await bridge.level_studio_open_target(logicalPath),
    );
    if (typeof targetEnvelope.ok !== "boolean") {
      throw storeError(
        "level target lookup result has no `ok` flag",
        MALFORMED_LEVEL_RESULT_CODE,
      );
    }
    if (!targetEnvelope.ok) throw typedLevelError(targetEnvelope.error);
    const assetId = targetEnvelope.asset_id;
    if (typeof assetId !== "string" || assetId.length === 0) {
      throw storeError(
        "level target lookup success carries no asset_id",
        MALFORMED_LEVEL_RESULT_CODE,
      );
    }
    // The existing OPFS/GUI open path loads the body and focuses the
    // asset. It throws plain strings at this untyped seam ("Asset not
    // found: …", "Parse error: …"); classify them without inventing a
    // domain code the Rust envelope does not emit.
    try {
      await bridge.open_scene_asset(assetId);
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      if (message.startsWith("Asset not found: ")) {
        throw notFound(message);
      }
      throw storeError(message, "store_error");
    }
    const { asset, levelRevision } = await readLevelSession("asset.open");
    if (!asset || asset.asset_id !== assetId) {
      throw storeError(
        "asset.open did not focus the requested asset in the graphic session",
        MALFORMED_LEVEL_RESULT_CODE,
      );
    }
    return {
      ok: true,
      tool: "asset.open",
      asset,
      revision: levelRevision,
    };
  }

  interface LevelMutationGuards {
    expectedRevision: string | undefined;
    includeSnapshot: boolean;
  }

  interface LevelEffectCheck {
    /** Verify the envelope's own effect echo; mismatch text or null. */
    echo: (result: Record<string, unknown>) => string | null;
    /** Verify the post-command snapshot; mismatch text or null. */
    snapshot: (state: Record<string, unknown>) => string | null;
  }

  /** Tile layer `layerId` inside a serialized `asset_state` snapshot. */
  function snapshotTileLayer(
    state: Record<string, unknown>,
    layerId: string,
  ): Record<string, unknown> | null {
    const layers = Array.isArray(state.layers) ? state.layers : null;
    if (!layers) return null;
    for (const layer of layers) {
      if (!isRecord(layer)) continue;
      if (layer.kind === "tile" && layer.id === layerId) return layer;
    }
    return null;
  }

  function snapshotTileGrid(
    layer: Record<string, unknown>,
  ): Record<string, unknown> {
    return isRecord(layer.grid) ? layer.grid : {};
  }

  async function runLevelMutation(
    tool: string,
    args: Record<string, unknown>,
    execute: (
      bridge: NonNullable<WebMcpGatewayLike["bridge"]>,
      guards: LevelMutationGuards,
      logicalPath: string,
    ) => unknown | Promise<unknown>,
    verify: LevelEffectCheck,
  ): Promise<Record<string, unknown>> {
    const logicalPath = argString(args, "logical_path");
    const expectedRevision = argOptString(args, "expected_revision");
    if (expectedRevision !== undefined && expectedRevision.length === 0) {
      throw invalidInput(
        "argument `expected_revision` must be a non-empty string",
      );
    }
    const includeSnapshot = argOptBoolean(args, "include_snapshot") ?? false;
    const bridge = levelBridge(tool);
    const result = decodeLevelResult(
      await execute(bridge, { expectedRevision, includeSnapshot }, logicalPath),
    );
    if (typeof result.ok !== "boolean") {
      throw storeError(
        "level bridge result has no `ok` flag",
        MALFORMED_LEVEL_RESULT_CODE,
      );
    }
    if (!result.ok) throw typedLevelError(result.error);
    const levelRevision = result.revision;
    if (typeof levelRevision !== "string" || levelRevision.length === 0) {
      throw storeError(
        "level bridge success carries no revision",
        MALFORMED_LEVEL_RESULT_CODE,
      );
    }
    const delta = result.delta;
    if (!isRecord(delta)) {
      throw storeError(
        "level bridge success carries no delta",
        MALFORMED_LEVEL_RESULT_CODE,
      );
    }
    const beforeRevision = delta.before_revision;
    const afterRevision = delta.after_revision;
    const changed = delta.changed;
    if (
      (beforeRevision !== null && typeof beforeRevision !== "string") ||
      typeof afterRevision !== "string" ||
      afterRevision.length === 0 ||
      (typeof beforeRevision === "string" && beforeRevision.length === 0) ||
      !Array.isArray(changed) ||
      !changed.every((section) => typeof section === "string")
    ) {
      throw storeError(
        "level bridge delta is malformed",
        MALFORMED_LEVEL_RESULT_CODE,
      );
    }
    if (afterRevision !== levelRevision) {
      throw storeError(
        "level bridge revision diverges from delta.after_revision",
        MALFORMED_LEVEL_RESULT_CODE,
      );
    }
    if (expectedRevision !== undefined && beforeRevision !== expectedRevision) {
      throw storeError(
        "level bridge delta.before_revision diverges from the requested expected_revision",
        MALFORMED_LEVEL_RESULT_CODE,
      );
    }
    if (beforeRevision !== null && beforeRevision === afterRevision) {
      throw typedToolError(
        EFFECT_NO_OP_CODE,
        `level ${tool} made no change: the requested state already held`,
      );
    }
    const responseMode = result.response_mode;
    if (
      responseMode !== undefined &&
      responseMode !== "delta" &&
      responseMode !== "snapshot"
    ) {
      throw storeError(
        "level bridge response_mode is malformed",
        MALFORMED_LEVEL_RESULT_CODE,
      );
    }
    let state: Record<string, unknown> | null = null;
    if (includeSnapshot) {
      if (responseMode !== "snapshot" || !isRecord(result.state)) {
        throw storeError(
          "level bridge snapshot was requested but the full state is missing",
          MALFORMED_LEVEL_RESULT_CODE,
        );
      }
      state = result.state;
    } else if (responseMode === "snapshot" && isRecord(result.state)) {
      state = result.state;
    }
    const echoMismatch = verify.echo(result);
    if (echoMismatch) {
      throw typedToolError(EFFECT_UNCONFIRMED_CODE, echoMismatch);
    }
    if (state !== null) {
      const snapshotMismatch = verify.snapshot(state);
      if (snapshotMismatch) {
        throw typedToolError(EFFECT_UNCONFIRMED_CODE, snapshotMismatch);
      }
    }
    const assetId = result.asset_id;
    const logicalPathEcho = result.logical_path;
    if (
      typeof assetId !== "string" ||
      assetId.length === 0 ||
      typeof logicalPathEcho !== "string" ||
      logicalPathEcho.length === 0
    ) {
      throw storeError(
        "level bridge success carries no asset identity",
        MALFORMED_LEVEL_RESULT_CODE,
      );
    }
    const payload: Record<string, unknown> = {
      ok: true,
      tool,
      asset_id: assetId,
      logical_path: logicalPathEcho,
      revision: levelRevision,
      delta: {
        before_revision: beforeRevision,
        after_revision: afterRevision,
        changed: [...changed],
      },
      response_mode: responseMode ?? (includeSnapshot ? "snapshot" : "delta"),
    };
    if (result.layer_id !== undefined) payload.layer_id = result.layer_id;
    if (result.layer !== undefined) payload.layer = result.layer;
    if (result.cell !== undefined) payload.cell = result.cell;
    if (state !== null) payload.asset_state = state;
    return payload;
  }

  async function assetCreateTileLayer(
    args: Record<string, unknown>,
  ): Promise<Record<string, unknown>> {
    const layerId = argString(args, "layer_id");
    const name = argString(args, "name");
    const tilesetId = argString(args, "tileset_id");
    const gridWidth = argOptUint(args, "grid_width");
    const gridHeight = argOptUint(args, "grid_height");
    const expectedWidth = gridWidth ?? 50;
    const expectedHeight = gridHeight ?? 50;
    return runLevelMutation(
      "asset.create_tile_layer",
      args,
      (bridge, guards, logicalPath) => {
        if (typeof bridge.level_studio_create_tile_layer !== "function") {
          throw storeError(
            "level mutation not available on this gateway (level_studio_create_tile_layer)",
            EXPORT_NOT_AVAILABLE_CODE,
          );
        }
        return bridge.level_studio_create_tile_layer(
          logicalPath,
          layerId,
          name,
          tilesetId,
          gridWidth ?? null,
          gridHeight ?? null,
          guards.expectedRevision ?? null,
          guards.includeSnapshot,
        );
      },
      {
        echo: (result) => {
          if (result.layer_id !== layerId) {
            return `level result layer_id '${String(result.layer_id)}' does not match requested '${layerId}'`;
          }
          const layer = isRecord(result.layer) ? result.layer : null;
          if (!layer) {
            return `level result carries no layer summary for '${layerId}'`;
          }
          if (layer.id !== layerId) {
            return `level result layer id '${String(layer.id)}' does not match requested '${layerId}'`;
          }
          if (layer.tileset_id !== tilesetId) {
            return `level result layer '${layerId}' tileset_id does not match requested '${tilesetId}'`;
          }
          if (layer.name !== name) {
            return `level result layer '${layerId}' name does not match requested '${name}'`;
          }
          if (
            layer.grid_width !== expectedWidth ||
            layer.grid_height !== expectedHeight
          ) {
            return `level result layer '${layerId}' grid dimensions do not match ${expectedWidth}x${expectedHeight}`;
          }
          if (layer.tile_count !== 0) {
            return `level result layer '${layerId}' is not empty`;
          }
          return null;
        },
        snapshot: (state) => {
          const layer = snapshotTileLayer(state, layerId);
          if (!layer) {
            return `level result snapshot has no tile layer '${layerId}'`;
          }
          if (layer.tileset_id !== tilesetId) {
            return `level result snapshot layer '${layerId}' tileset_id does not match requested '${tilesetId}'`;
          }
          if (Object.keys(snapshotTileGrid(layer)).length !== 0) {
            return `level result snapshot layer '${layerId}' is not empty`;
          }
          return null;
        },
      },
    );
  }

  async function assetPaintTile(
    args: Record<string, unknown>,
  ): Promise<Record<string, unknown>> {
    const layerId = argString(args, "layer_id");
    const x = argInt(args, "x");
    const y = argInt(args, "y");
    const tilesetId = argString(args, "tileset_id");
    const localIndex = argUint(args, "local_index");
    return runLevelMutation(
      "asset.paint_tile",
      args,
      (bridge, guards, logicalPath) => {
        if (typeof bridge.level_studio_paint_tile !== "function") {
          throw storeError(
            "level mutation not available on this gateway (level_studio_paint_tile)",
            EXPORT_NOT_AVAILABLE_CODE,
          );
        }
        return bridge.level_studio_paint_tile(
          logicalPath,
          layerId,
          x,
          y,
          tilesetId,
          localIndex,
          guards.expectedRevision ?? null,
          guards.includeSnapshot,
        );
      },
      {
        echo: (result) => {
          if (result.layer_id !== layerId) {
            return `level result layer_id '${String(result.layer_id)}' does not match requested '${layerId}'`;
          }
          const cell = isRecord(result.cell) ? result.cell : null;
          if (!cell) {
            return `level result carries no painted cell echo for (${x}, ${y}) on layer '${layerId}'`;
          }
          if (cell.layer_id !== layerId || cell.x !== x || cell.y !== y) {
            return `level result painted cell echo does not match (${x}, ${y}) on layer '${layerId}'`;
          }
          if (
            cell.tileset_id !== tilesetId ||
            cell.local_index !== localIndex
          ) {
            return `level result painted cell does not carry the requested tile ${tilesetId}#${localIndex}`;
          }
          return null;
        },
        snapshot: (state) => {
          const layer = snapshotTileLayer(state, layerId);
          if (!layer) {
            return `level result snapshot has no tile layer '${layerId}'`;
          }
          const grid = snapshotTileGrid(layer);
          const tile = grid[`${x},${y}`];
          if (!isRecord(tile)) {
            return `level result snapshot has no tile at (${x}, ${y}) on layer '${layerId}'`;
          }
          if (
            tile.tileset_id !== tilesetId ||
            tile.local_index !== localIndex
          ) {
            return `level result snapshot tile at (${x}, ${y}) on layer '${layerId}' does not carry the requested tile ${tilesetId}#${localIndex}`;
          }
          return null;
        },
      },
    );
  }

  async function assetEraseTile(
    args: Record<string, unknown>,
  ): Promise<Record<string, unknown>> {
    const layerId = argString(args, "layer_id");
    const x = argInt(args, "x");
    const y = argInt(args, "y");
    return runLevelMutation(
      "asset.erase_tile",
      args,
      (bridge, guards, logicalPath) => {
        if (typeof bridge.level_studio_erase_tile !== "function") {
          throw storeError(
            "level mutation not available on this gateway (level_studio_erase_tile)",
            EXPORT_NOT_AVAILABLE_CODE,
          );
        }
        return bridge.level_studio_erase_tile(
          logicalPath,
          layerId,
          x,
          y,
          guards.expectedRevision ?? null,
          guards.includeSnapshot,
        );
      },
      {
        echo: (result) => {
          if (result.layer_id !== layerId) {
            return `level result layer_id '${String(result.layer_id)}' does not match requested '${layerId}'`;
          }
          const cell = isRecord(result.cell) ? result.cell : null;
          if (!cell) {
            return `level result carries no erased cell echo for (${x}, ${y}) on layer '${layerId}'`;
          }
          if (
            cell.layer_id !== layerId ||
            cell.x !== x ||
            cell.y !== y ||
            cell.erased !== true
          ) {
            return `level result erased cell echo does not match (${x}, ${y}) on layer '${layerId}'`;
          }
          return null;
        },
        snapshot: (state) => {
          const layer = snapshotTileLayer(state, layerId);
          if (!layer) {
            return `level result snapshot has no tile layer '${layerId}'`;
          }
          const grid = snapshotTileGrid(layer);
          if (Object.prototype.hasOwnProperty.call(grid, `${x},${y}`)) {
            return `level result snapshot still has a tile at (${x}, ${y}) on layer '${layerId}'`;
          }
          return null;
        },
      },
    );
  }

  // ── TASK-795 guarded animation lane (open graphic session, Rust domain) ──
  // The four animation tools derive from their passports' WebMcp
  // surface and execute over the focused SceneDocument through the
  // WASM animation bridge the Inspector Animation section uses.
  // The adapter reimplements no clip logic: Rust applies the shared
  // model clip operations on the focused document and answers a
  // JSON envelope with its own delta (and `state` when requested).
  // The adapter validates argument shapes, forwards the session
  // identity (`expected_scene_id`) and revision CAS token
  // (`expected_revision`), and accredits a mutation only when the
  // bridge envelope's own delta, effect echo and (when present)
  // snapshot confirm the requested effect. Bridge errors keep
  // their typed code verbatim in `error.cause` (`not_found`,
  // `invalid_input`, `revision_conflict`, `session_changed`,
  // `effect_no_op`, …) — the shared `AnimClipPublicError` objects
  // the native SceneService emits for the same rejection.

  function rejectAnimPath(tool: string, args: Record<string, unknown>): void {
    const path = argOptString(args, "path");
    if (path !== undefined) {
      throw invalidInput(
        `the graphic-session \`${tool}\` has no \`path\` argument; it operates on the open session`,
      );
    }
  }

  function animBridge(tool: string) {
    const bridge = deps.gateway.bridge;
    if (!bridge) {
      throw storeError(
        `animation bridge not available on this gateway (${tool})`,
        EXPORT_NOT_AVAILABLE_CODE,
      );
    }
    return bridge;
  }

  function decodeAnimResult(raw: unknown): Record<string, unknown> {
    let value: unknown = raw;
    if (typeof raw === "string") {
      try {
        value = JSON.parse(raw);
      } catch {
        throw storeError(
          "animation bridge returned non-JSON output",
          MALFORMED_ANIM_RESULT_CODE,
        );
      }
    }
    if (!isRecord(value)) {
      throw storeError(
        "animation bridge returned a malformed result",
        MALFORMED_ANIM_RESULT_CODE,
      );
    }
    return value;
  }

  function typedAnimError(error: unknown): ToolError {
    if (!isRecord(error)) {
      return storeError(
        "animation bridge failure carries no typed error",
        MALFORMED_ANIM_RESULT_CODE,
      );
    }
    const code = error.code;
    const message = error.message;
    if (
      typeof code !== "string" ||
      code.length === 0 ||
      typeof message !== "string"
    ) {
      return storeError(
        "animation bridge failure carries a malformed typed error",
        MALFORMED_ANIM_RESULT_CODE,
      );
    }
    const extra: Record<string, unknown> = { cause: code };
    for (const [key, value] of Object.entries(error)) {
      if (key !== "code" && key !== "message") extra[key] = value;
    }
    return new ToolError(publicCodeForTypedCause(code), message, extra);
  }

  /** Focused scene identity + revision + clip definitions (or nulls). */
  async function readAnimSession(tool: string): Promise<{
    sceneId: string | null;
    animRevision: string | null;
    clips: Record<string, unknown>[];
  }> {
    const bridge = animBridge(tool);
    if (typeof bridge.get_anim_studio !== "function") {
      throw storeError(
        `animation studio read not available on this gateway (${tool})`,
        EXPORT_NOT_AVAILABLE_CODE,
      );
    }
    const result = decodeAnimResult(await bridge.get_anim_studio());
    if (typeof result.ok !== "boolean") {
      throw storeError(
        "animation studio read result has no `ok` flag",
        MALFORMED_ANIM_RESULT_CODE,
      );
    }
    if (!result.ok) throw typedAnimError(result.error);
    const rawSceneId = result.scene_id;
    const rawRevision = result.revision;
    const rawClips = result.clips;
    if (rawSceneId === null || rawSceneId === undefined) {
      if (
        (rawRevision !== null && rawRevision !== undefined) ||
        !Array.isArray(rawClips) ||
        rawClips.length !== 0
      ) {
        throw storeError(
          "animation studio read result is malformed (scene null with revision/clips)",
          MALFORMED_ANIM_RESULT_CODE,
        );
      }
      return { sceneId: null, animRevision: null, clips: [] };
    }
    if (
      typeof rawSceneId !== "string" ||
      rawSceneId.length === 0 ||
      typeof rawRevision !== "string" ||
      rawRevision.length === 0 ||
      !Array.isArray(rawClips) ||
      !rawClips.every((clip) => isRecord(clip))
    ) {
      throw storeError(
        "animation studio read result is malformed (scene/revision/clips)",
        MALFORMED_ANIM_RESULT_CODE,
      );
    }
    return {
      sceneId: rawSceneId,
      animRevision: rawRevision,
      clips: rawClips as Record<string, unknown>[],
    };
  }

  function animSessionChanged(
    expectedSceneId: string | undefined,
    actualSceneId: string | null,
  ): ToolError {
    return new ToolError(
      publicCodeForTypedCause(SESSION_CHANGED_CODE),
      actualSceneId === null
        ? "no scene is open in the graphic session; nothing was mutated"
        : `graphic session changed: expected scene ${expectedSceneId ?? "<any>"}, actual ${actualSceneId}; nothing was mutated`,
      {
        cause: SESSION_CHANGED_CODE,
        expected_scene_id: expectedSceneId ?? null,
        actual_scene_id: actualSceneId,
      },
    );
  }

  async function animClipList(
    args: Record<string, unknown>,
  ): Promise<Record<string, unknown>> {
    rejectAnimPath("anim.clip_list", args);
    const expectedSceneId = argOptString(args, "expected_scene_id");
    if (expectedSceneId !== undefined && expectedSceneId.length === 0) {
      throw invalidInput(
        "argument `expected_scene_id` must be a non-empty string",
      );
    }
    const { sceneId, animRevision, clips } =
      await readAnimSession("anim.clip_list");
    if (sceneId === null) throw animSessionChanged(expectedSceneId, null);
    if (expectedSceneId !== undefined && expectedSceneId !== sceneId) {
      throw animSessionChanged(expectedSceneId, sceneId);
    }
    return {
      ok: true,
      tool: "anim.clip_list",
      scene_id: sceneId,
      revision: animRevision,
      clips,
      count: clips.length,
    };
  }

  interface AnimMutationGuards {
    expectedSceneId: string | undefined;
    expectedRevision: string | undefined;
    includeSnapshot: boolean;
  }

  interface AnimEffectCheck {
    /** Verify the envelope's own effect echo; mismatch text or null. */
    echo: (result: Record<string, unknown>) => string | null;
    /** Verify the post-command snapshot; mismatch text or null. */
    snapshot: (state: Record<string, unknown>) => string | null;
  }

  async function runAnimMutation(
    tool: string,
    args: Record<string, unknown>,
    execute: (
      bridge: NonNullable<WebMcpGatewayLike["bridge"]>,
      guards: AnimMutationGuards,
    ) => unknown | Promise<unknown>,
    verify: AnimEffectCheck,
  ): Promise<Record<string, unknown>> {
    rejectAnimPath(tool, args);
    const expectedSceneId = argOptString(args, "expected_scene_id");
    if (expectedSceneId !== undefined && expectedSceneId.length === 0) {
      throw invalidInput(
        "argument `expected_scene_id` must be a non-empty string",
      );
    }
    const expectedRevision = argOptString(args, "expected_revision");
    if (expectedRevision !== undefined && expectedRevision.length === 0) {
      throw invalidInput(
        "argument `expected_revision` must be a non-empty string",
      );
    }
    const includeSnapshot = argOptBoolean(args, "include_snapshot") ?? false;
    const bridge = animBridge(tool);
    const result = decodeAnimResult(
      await execute(bridge, {
        expectedSceneId,
        expectedRevision,
        includeSnapshot,
      }),
    );
    if (typeof result.ok !== "boolean") {
      throw storeError(
        "animation bridge result has no `ok` flag",
        MALFORMED_ANIM_RESULT_CODE,
      );
    }
    if (!result.ok) throw typedAnimError(result.error);
    const animRevision = result.revision;
    if (typeof animRevision !== "string" || animRevision.length === 0) {
      throw storeError(
        "animation bridge success carries no revision",
        MALFORMED_ANIM_RESULT_CODE,
      );
    }
    const delta = result.delta;
    if (!isRecord(delta)) {
      throw storeError(
        "animation bridge success carries no delta",
        MALFORMED_ANIM_RESULT_CODE,
      );
    }
    const beforeRevision = delta.before_revision;
    const afterRevision = delta.after_revision;
    const changed = delta.changed;
    if (
      (beforeRevision !== null && typeof beforeRevision !== "string") ||
      typeof afterRevision !== "string" ||
      afterRevision.length === 0 ||
      (typeof beforeRevision === "string" && beforeRevision.length === 0) ||
      !Array.isArray(changed) ||
      !changed.every((section) => typeof section === "string")
    ) {
      throw storeError(
        "animation bridge delta is malformed",
        MALFORMED_ANIM_RESULT_CODE,
      );
    }
    if (afterRevision !== animRevision) {
      throw storeError(
        "animation bridge revision diverges from delta.after_revision",
        MALFORMED_ANIM_RESULT_CODE,
      );
    }
    if (expectedRevision !== undefined && beforeRevision !== expectedRevision) {
      throw storeError(
        "animation bridge delta.before_revision diverges from the requested expected_revision",
        MALFORMED_ANIM_RESULT_CODE,
      );
    }
    if (beforeRevision !== null && beforeRevision === afterRevision) {
      throw typedToolError(
        EFFECT_NO_OP_CODE,
        `animation ${tool} made no change: the requested state already held`,
      );
    }
    const responseMode = result.response_mode;
    if (
      responseMode !== undefined &&
      responseMode !== "delta" &&
      responseMode !== "snapshot"
    ) {
      throw storeError(
        "animation bridge response_mode is malformed",
        MALFORMED_ANIM_RESULT_CODE,
      );
    }
    let state: Record<string, unknown> | null = null;
    if (includeSnapshot) {
      if (responseMode !== "snapshot" || !isRecord(result.state)) {
        throw storeError(
          "animation bridge snapshot was requested but the full state is missing",
          MALFORMED_ANIM_RESULT_CODE,
        );
      }
      state = result.state;
    } else if (responseMode === "snapshot" && isRecord(result.state)) {
      state = result.state;
    }
    const echoMismatch = verify.echo(result);
    if (echoMismatch) {
      throw typedToolError(EFFECT_UNCONFIRMED_CODE, echoMismatch);
    }
    if (state !== null) {
      const snapshotMismatch = verify.snapshot(state);
      if (snapshotMismatch) {
        throw typedToolError(EFFECT_UNCONFIRMED_CODE, snapshotMismatch);
      }
    }
    const sceneId = result.scene_id;
    if (typeof sceneId !== "string" || sceneId.length === 0) {
      throw storeError(
        "animation bridge success carries no scene identity",
        MALFORMED_ANIM_RESULT_CODE,
      );
    }
    const payload: Record<string, unknown> = {
      ok: true,
      tool,
      scene_id: sceneId,
      revision: animRevision,
      delta: {
        before_revision: beforeRevision,
        after_revision: afterRevision,
        changed: [...changed],
      },
      response_mode: responseMode ?? (includeSnapshot ? "snapshot" : "delta"),
    };
    for (const key of [
      "clip",
      "previous_clip",
      "marker",
      "entity_id",
      "clip_auto_play",
      "previous_clip_auto_play",
    ]) {
      if (result[key] !== undefined) payload[key] = result[key];
    }
    if (state !== null) payload.scene_state = state;
    return payload;
  }

  interface NormalizedAnimClip {
    name: string;
    atlas: string;
    frames: Array<{ x: number; y: number; w: number; h: number }>;
    frameDurationMs: number;
    loop: boolean;
    markers: Array<{ name: string; elapsed_ms: number }>;
  }

  /** Shallow shape validation of the requested clip (Rust validates). */
  function normalizeRequestedClip(
    args: Record<string, unknown>,
  ): NormalizedAnimClip {
    const clip = args.clip;
    if (!isRecord(clip)) {
      throw invalidInput("argument `clip` must be an AnimationClip object");
    }
    if (typeof clip.name !== "string" || clip.name.length === 0) {
      throw invalidInput("argument `clip.name` must be a non-empty string");
    }
    if (!Array.isArray(clip.frames)) {
      throw invalidInput("argument `clip.frames` must be an array");
    }
    const frames = clip.frames.map((frame, index) => {
      if (
        !isRecord(frame) ||
        typeof frame.x !== "number" ||
        typeof frame.y !== "number" ||
        typeof frame.w !== "number" ||
        typeof frame.h !== "number"
      ) {
        throw invalidInput(
          `argument \`clip.frames[${index}]\` must carry numeric x/y/w/h`,
        );
      }
      return { x: frame.x, y: frame.y, w: frame.w, h: frame.h };
    });
    if (
      typeof clip.frame_duration_ms !== "number" ||
      !Number.isFinite(clip.frame_duration_ms)
    ) {
      throw invalidInput(
        "argument `clip.frame_duration_ms` must be a finite number",
      );
    }
    if (clip.atlas !== undefined && typeof clip.atlas !== "string") {
      throw invalidInput("argument `clip.atlas` must be a string");
    }
    if (clip.loop !== undefined && typeof clip.loop !== "boolean") {
      throw invalidInput("argument `clip.loop` must be a boolean");
    }
    const rawMarkers = clip.markers === undefined ? [] : clip.markers;
    if (!Array.isArray(rawMarkers)) {
      throw invalidInput("argument `clip.markers` must be an array");
    }
    const markers = rawMarkers.map((marker, index) => {
      if (
        !isRecord(marker) ||
        typeof marker.name !== "string" ||
        typeof marker.elapsed_ms !== "number"
      ) {
        throw invalidInput(
          `argument \`clip.markers[${index}]\` must carry name and elapsed_ms`,
        );
      }
      return { name: marker.name, elapsed_ms: marker.elapsed_ms };
    });
    return {
      name: clip.name,
      atlas: typeof clip.atlas === "string" ? clip.atlas : "",
      frames,
      frameDurationMs: clip.frame_duration_ms,
      loop: clip.loop === true,
      markers,
    };
  }

  /** Field-by-field clip accreditation; mismatch text or null. */
  function animClipMismatch(
    candidate: unknown,
    expected: NormalizedAnimClip,
    where: string,
  ): string | null {
    if (!isRecord(candidate)) {
      return `${where} carries no clip object for '${expected.name}'`;
    }
    if (candidate.name !== expected.name) {
      return `${where} clip name '${String(candidate.name)}' does not match requested '${expected.name}'`;
    }
    const atlas = typeof candidate.atlas === "string" ? candidate.atlas : "";
    if (atlas !== expected.atlas) {
      return `${where} clip '${expected.name}' atlas does not match requested '${expected.atlas}'`;
    }
    if (candidate.frame_duration_ms !== expected.frameDurationMs) {
      return `${where} clip '${expected.name}' frame_duration_ms does not match requested ${expected.frameDurationMs}`;
    }
    const loopValue = candidate.loop === undefined ? false : candidate.loop;
    if (loopValue !== expected.loop) {
      return `${where} clip '${expected.name}' loop does not match requested ${expected.loop}`;
    }
    const frames = Array.isArray(candidate.frames) ? candidate.frames : [];
    if (frames.length !== expected.frames.length) {
      return `${where} clip '${expected.name}' has ${frames.length} frames, expected ${expected.frames.length}`;
    }
    for (let i = 0; i < frames.length; i += 1) {
      const frame = frames[i];
      const wanted = expected.frames[i];
      if (
        !isRecord(frame) ||
        frame.x !== wanted.x ||
        frame.y !== wanted.y ||
        frame.w !== wanted.w ||
        frame.h !== wanted.h
      ) {
        return `${where} clip '${expected.name}' frame ${i} does not match the requested rectangle`;
      }
    }
    const markers = Array.isArray(candidate.markers) ? candidate.markers : [];
    if (markers.length !== expected.markers.length) {
      return `${where} clip '${expected.name}' has ${markers.length} markers, expected ${expected.markers.length}`;
    }
    for (let i = 0; i < markers.length; i += 1) {
      const marker = markers[i];
      const wanted = expected.markers[i];
      if (
        !isRecord(marker) ||
        marker.name !== wanted.name ||
        marker.elapsed_ms !== wanted.elapsed_ms
      ) {
        return `${where} clip '${expected.name}' marker ${i} does not match the requested '${wanted.name}'`;
      }
    }
    return null;
  }

  /** Clip named `clipName` inside a serialized `scene_state` snapshot. */
  function snapshotAnimClip(
    state: Record<string, unknown>,
    clipName: string,
  ): Record<string, unknown> | null {
    const clips = Array.isArray(state.animation_clips)
      ? state.animation_clips
      : null;
    if (!clips) return null;
    for (const clip of clips) {
      if (isRecord(clip) && clip.name === clipName) return clip;
    }
    return null;
  }

  /** `editor.Sprite2D` values of `entityId` in a snapshot, or null. */
  function snapshotSpriteValues(
    state: Record<string, unknown>,
    entityId: string,
  ): Record<string, unknown> | null {
    const entities = Array.isArray(state.entities) ? state.entities : null;
    if (!entities) return null;
    for (const entity of entities) {
      if (!isRecord(entity) || entity.id !== entityId) continue;
      const components = Array.isArray(entity.components)
        ? entity.components
        : [];
      for (const component of components) {
        if (
          isRecord(component) &&
          component.type_id === "editor.Sprite2D" &&
          isRecord(component.values)
        ) {
          return component.values;
        }
      }
      return null;
    }
    return null;
  }

  function animClipUpsert(
    args: Record<string, unknown>,
  ): Promise<Record<string, unknown>> {
    const requested = normalizeRequestedClip(args);
    return runAnimMutation(
      "anim.clip_upsert",
      args,
      (bridge, guards) => {
        if (typeof bridge.anim_studio_upsert_clip !== "function") {
          throw storeError(
            "animation mutation not available on this gateway (anim_studio_upsert_clip)",
            EXPORT_NOT_AVAILABLE_CODE,
          );
        }
        return bridge.anim_studio_upsert_clip(
          JSON.stringify(args.clip),
          guards.expectedSceneId ?? null,
          guards.expectedRevision ?? null,
          guards.includeSnapshot,
        );
      },
      {
        echo: (result) =>
          animClipMismatch(result.clip, requested, "anim result"),
        snapshot: (state) => {
          const clip = snapshotAnimClip(state, requested.name);
          if (!clip) {
            return `anim result snapshot has no clip '${requested.name}'`;
          }
          return animClipMismatch(clip, requested, "anim result snapshot");
        },
      },
    );
  }

  function animMarkerAdd(
    args: Record<string, unknown>,
  ): Promise<Record<string, unknown>> {
    const clipName = argString(args, "clip_name");
    const markerName = argString(args, "name");
    const elapsedMs = argUint(args, "elapsed_ms");
    const markerMismatch = (clip: unknown, where: string): string | null => {
      if (!isRecord(clip) || clip.name !== clipName) {
        return `${where} carries no clip '${clipName}'`;
      }
      const markers = Array.isArray(clip.markers) ? clip.markers : [];
      const found = markers.some(
        (marker) =>
          isRecord(marker) &&
          marker.name === markerName &&
          marker.elapsed_ms === elapsedMs,
      );
      if (!found) {
        return `${where} clip '${clipName}' has no marker '${markerName}' at ${elapsedMs} ms`;
      }
      return null;
    };
    return runAnimMutation(
      "anim.marker_add",
      args,
      (bridge, guards) => {
        if (typeof bridge.anim_studio_marker_add !== "function") {
          throw storeError(
            "animation mutation not available on this gateway (anim_studio_marker_add)",
            EXPORT_NOT_AVAILABLE_CODE,
          );
        }
        return bridge.anim_studio_marker_add(
          clipName,
          markerName,
          elapsedMs,
          guards.expectedSceneId ?? null,
          guards.expectedRevision ?? null,
          guards.includeSnapshot,
        );
      },
      {
        echo: (result) => {
          const marker = isRecord(result.marker) ? result.marker : null;
          if (
            !marker ||
            marker.name !== markerName ||
            marker.elapsed_ms !== elapsedMs
          ) {
            return `anim result marker echo does not match '${markerName}' at ${elapsedMs} ms on clip '${clipName}'`;
          }
          return markerMismatch(result.clip, "anim result");
        },
        snapshot: (state) =>
          markerMismatch(
            snapshotAnimClip(state, clipName),
            "anim result snapshot",
          ),
      },
    );
  }

  function animAssign(
    args: Record<string, unknown>,
  ): Promise<Record<string, unknown>> {
    const entityId = argString(args, "entity_id");
    const rawClipName = argOptString(args, "clip_name");
    const requestedClip =
      rawClipName !== undefined && rawClipName.trim().length > 0
        ? rawClipName.trim()
        : null;
    const autoPlay = argOptBoolean(args, "auto_play") ?? true;
    return runAnimMutation(
      "anim.assign",
      args,
      (bridge, guards) => {
        if (typeof bridge.anim_studio_assign !== "function") {
          throw storeError(
            "animation mutation not available on this gateway (anim_studio_assign)",
            EXPORT_NOT_AVAILABLE_CODE,
          );
        }
        return bridge.anim_studio_assign(
          entityId,
          requestedClip ?? "",
          autoPlay,
          guards.expectedSceneId ?? null,
          guards.expectedRevision ?? null,
          guards.includeSnapshot,
        );
      },
      {
        echo: (result) => {
          if (result.entity_id !== entityId) {
            return `anim result entity_id '${String(result.entity_id)}' does not match requested '${entityId}'`;
          }
          if (result.clip !== requestedClip) {
            return `anim result clip does not match requested '${requestedClip ?? "<clear>"}' for entity '${entityId}'`;
          }
          if (requestedClip !== null && result.clip_auto_play !== autoPlay) {
            return `anim result clip_auto_play does not match requested ${autoPlay} for entity '${entityId}'`;
          }
          if (requestedClip === null && result.clip_auto_play !== null) {
            return `anim result clip_auto_play must be null on clear for entity '${entityId}'`;
          }
          return null;
        },
        snapshot: (state) => {
          const values = snapshotSpriteValues(state, entityId);
          if (!values) {
            return `anim result snapshot has no editor.Sprite2D binding for entity '${entityId}'`;
          }
          if (requestedClip !== null) {
            if (values.clip !== requestedClip) {
              return `anim result snapshot entity '${entityId}' clip does not match requested '${requestedClip}'`;
            }
            if (values.clip_auto_play !== autoPlay) {
              return `anim result snapshot entity '${entityId}' clip_auto_play does not match requested ${autoPlay}`;
            }
            return null;
          }
          if ("clip" in values || "clip_auto_play" in values) {
            return `anim result snapshot entity '${entityId}' binding keys survive a clear`;
          }
          return null;
        },
      },
    );
  }

  // ── TASK-797 guarded logic lane (open graphic session, Rust domain) ────
  // The four logic tools derive from their passports' WebMcp surface
  // and execute over the focused logic graph (plus the focused scene
  // for binds) through the WASM logic bridge the Logic Graph editor
  // uses. The adapter reimplements no logic: Rust resolves the
  // catalog target, applies the shared model `LogicCommand` on the
  // focused graph, records the session operation log and answers a
  // JSON envelope with its own delta (and `state` when requested).
  // The adapter validates argument shapes, forwards the graph
  // identity + revision CAS tokens and accredits a mutation only
  // when the bridge envelope's own delta, effect echo and (when
  // present) snapshot confirm the requested effect. Bridge errors
  // keep their typed code verbatim in `error.cause` (`not_found`,
  // `already_exists`, `invalid_input`, `revision_conflict`,
  // `session_changed`, `effect_no_op`, …) — the same shared
  // `LogicPublicError` objects CLI/MCP return.

  function logicBridge(tool: string) {
    const bridge = deps.gateway.bridge;
    if (!bridge) {
      throw storeError(
        `logic bridge not available on this gateway (${tool})`,
        EXPORT_NOT_AVAILABLE_CODE,
      );
    }
    return bridge;
  }

  function decodeLogicResult(raw: unknown): Record<string, unknown> {
    let value: unknown = raw;
    if (typeof raw === "string") {
      try {
        value = JSON.parse(raw);
      } catch {
        throw storeError(
          "logic bridge returned non-JSON output",
          MALFORMED_LOGIC_RESULT_CODE,
        );
      }
    }
    if (!isRecord(value)) {
      throw storeError(
        "logic bridge returned a malformed result",
        MALFORMED_LOGIC_RESULT_CODE,
      );
    }
    return value;
  }

  function typedLogicError(error: unknown): ToolError {
    if (!isRecord(error)) {
      return storeError(
        "logic bridge failure carries no typed error",
        MALFORMED_LOGIC_RESULT_CODE,
      );
    }
    const code = error.code;
    const message = error.message;
    if (
      typeof code !== "string" ||
      code.length === 0 ||
      typeof message !== "string"
    ) {
      return storeError(
        "logic bridge failure carries a malformed typed error",
        MALFORMED_LOGIC_RESULT_CODE,
      );
    }
    const extra: Record<string, unknown> = { cause: code };
    for (const [key, value] of Object.entries(error)) {
      if (key !== "code" && key !== "message") extra[key] = value;
    }
    return new ToolError(publicCodeForTypedCause(code), message, extra);
  }

  interface LogicSessionRead {
    graph: Record<string, unknown> | null;
    graphRevision: string | null;
    sceneId: string | null;
    sceneRevision: string | null;
  }

  /** Focused graph + scene summary with their revisions (or nulls). */
  async function readLogicSession(tool: string): Promise<LogicSessionRead> {
    const bridge = logicBridge(tool);
    if (typeof bridge.get_logic_studio !== "function") {
      throw storeError(
        `logic studio read not available on this gateway (${tool})`,
        EXPORT_NOT_AVAILABLE_CODE,
      );
    }
    const result = decodeLogicResult(await bridge.get_logic_studio());
    if (typeof result.ok !== "boolean") {
      throw storeError(
        "logic studio read result has no `ok` flag",
        MALFORMED_LOGIC_RESULT_CODE,
      );
    }
    if (!result.ok) throw typedLogicError(result.error);
    const readSide = (
      rawIdentity: unknown,
      rawRevision: unknown,
      label: string,
    ): [Record<string, unknown> | null, string | null] => {
      if (rawIdentity === null || rawIdentity === undefined) {
        if (rawRevision !== null && rawRevision !== undefined) {
          throw storeError(
            `logic studio read result carries a ${label} revision without an identity`,
            MALFORMED_LOGIC_RESULT_CODE,
          );
        }
        return [null, null];
      }
      if (
        !isRecord(rawIdentity) ||
        typeof rawRevision !== "string" ||
        rawRevision.length === 0
      ) {
        throw storeError(
          `logic studio read result is malformed (${label}/revision)`,
          MALFORMED_LOGIC_RESULT_CODE,
        );
      }
      return [rawIdentity, rawRevision];
    };
    const [graphRaw, graphRevision] = readSide(
      result.graph,
      result.graph_revision,
      "graph",
    );
    let graph: Record<string, unknown> | null = null;
    if (graphRaw !== null) {
      if (
        typeof graphRaw.asset_id !== "string" ||
        graphRaw.asset_id.length === 0 ||
        typeof graphRaw.logical_path !== "string" ||
        graphRaw.logical_path.length === 0 ||
        typeof graphRaw.version !== "number" ||
        typeof graphRaw.node_count !== "number" ||
        typeof graphRaw.edge_count !== "number"
      ) {
        throw storeError(
          "logic studio read result is malformed (graph summary)",
          MALFORMED_LOGIC_RESULT_CODE,
        );
      }
      graph = graphRaw;
    }
    const [sceneRaw, sceneRevision] = readSide(
      result.scene_id === null || result.scene_id === undefined
        ? null
        : { scene_id: result.scene_id },
      result.scene_revision,
      "scene",
    );
    const sceneId =
      sceneRaw !== null && typeof sceneRaw.scene_id === "string"
        ? sceneRaw.scene_id
        : null;
    if ((sceneRaw === null) !== (sceneId === null)) {
      throw storeError(
        "logic studio read result is malformed (scene identity)",
        MALFORMED_LOGIC_RESULT_CODE,
      );
    }
    return { graph, graphRevision, sceneId, sceneRevision };
  }

  async function logicOpen(
    args: Record<string, unknown>,
  ): Promise<Record<string, unknown>> {
    const logicalPath = argString(args, "logical_path");
    const bridge = logicBridge("logic.open");
    if (typeof bridge.logic_studio_open_target !== "function") {
      throw storeError(
        "logic studio target lookup not available on this gateway (logic.open)",
        EXPORT_NOT_AVAILABLE_CODE,
      );
    }
    if (typeof bridge.open_logic_graph_asset !== "function") {
      throw storeError(
        "logic graph open not available on this gateway (logic.open)",
        EXPORT_NOT_AVAILABLE_CODE,
      );
    }
    const targetEnvelope = decodeLogicResult(
      await bridge.logic_studio_open_target(logicalPath),
    );
    if (typeof targetEnvelope.ok !== "boolean") {
      throw storeError(
        "logic target lookup result has no `ok` flag",
        MALFORMED_LOGIC_RESULT_CODE,
      );
    }
    if (!targetEnvelope.ok) throw typedLogicError(targetEnvelope.error);
    const assetId = targetEnvelope.asset_id;
    const targetPath = targetEnvelope.logical_path;
    if (
      typeof assetId !== "string" ||
      assetId.length === 0 ||
      typeof targetPath !== "string" ||
      targetPath.length === 0
    ) {
      throw storeError(
        "logic target lookup success carries no asset identity",
        MALFORMED_LOGIC_RESULT_CODE,
      );
    }
    // The existing OPFS/GUI open path loads the body and focuses
    // the graph (returning the live copy when it is already
    // focused, TASK-780). It throws plain strings at this
    // untyped seam ("Logic graph not found: …"); classify them
    // without inventing a domain code the envelope does not emit.
    try {
      await bridge.open_logic_graph_asset(assetId);
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      if (message.startsWith("Logic graph not found: ")) {
        throw notFound(message);
      }
      throw storeError(message, "store_error");
    }
    const { graph, graphRevision, sceneId, sceneRevision } =
      await readLogicSession("logic.open");
    if (
      !graph ||
      graph.asset_id !== assetId ||
      graph.logical_path !== targetPath
    ) {
      throw storeError(
        "logic.open did not focus the requested graph in the graphic session",
        MALFORMED_LOGIC_RESULT_CODE,
      );
    }
    return {
      ok: true,
      tool: "logic.open",
      graph,
      revision: graphRevision,
      graph_revision: graphRevision,
      scene_id: sceneId,
      scene_revision: sceneRevision,
    };
  }

  interface LogicAccredited {
    revision: string;
    beforeRevision: string | null;
    changed: string[];
    responseMode: string;
    state: Record<string, unknown> | null;
  }

  /**
   * Accredit one logic mutation envelope: revision/delta
   * coherence, the requested CAS token, the no-op rule and the
   * snapshot-presence rule — the same checks the level lane
   * applies, over the logic envelope. Effect-echo and snapshot
   * content verification stay with each executor.
   */
  function accreditLogicEnvelope(
    tool: string,
    result: Record<string, unknown>,
    expectedRevision: string | undefined,
    includeSnapshot: boolean,
  ): LogicAccredited {
    if (typeof result.ok !== "boolean") {
      throw storeError(
        "logic bridge result has no `ok` flag",
        MALFORMED_LOGIC_RESULT_CODE,
      );
    }
    if (!result.ok) throw typedLogicError(result.error);
    const revision = result.revision;
    if (typeof revision !== "string" || revision.length === 0) {
      throw storeError(
        "logic bridge success carries no revision",
        MALFORMED_LOGIC_RESULT_CODE,
      );
    }
    const delta = result.delta;
    if (!isRecord(delta)) {
      throw storeError(
        "logic bridge success carries no delta",
        MALFORMED_LOGIC_RESULT_CODE,
      );
    }
    const beforeRevision = delta.before_revision;
    const afterRevision = delta.after_revision;
    const changed = delta.changed;
    if (
      typeof afterRevision !== "string" ||
      afterRevision.length === 0 ||
      (beforeRevision !== null && typeof beforeRevision !== "string") ||
      (typeof beforeRevision === "string" && beforeRevision.length === 0) ||
      !Array.isArray(changed) ||
      !changed.every((section) => typeof section === "string")
    ) {
      throw storeError(
        "logic bridge delta is malformed",
        MALFORMED_LOGIC_RESULT_CODE,
      );
    }
    if (afterRevision !== revision) {
      throw storeError(
        "logic bridge revision diverges from delta.after_revision",
        MALFORMED_LOGIC_RESULT_CODE,
      );
    }
    if (expectedRevision !== undefined && beforeRevision !== expectedRevision) {
      throw storeError(
        "logic bridge delta.before_revision diverges from the requested expected_revision",
        MALFORMED_LOGIC_RESULT_CODE,
      );
    }
    if (beforeRevision !== null && beforeRevision === afterRevision) {
      throw typedToolError(
        EFFECT_NO_OP_CODE,
        `logic ${tool} made no change: the requested state already held`,
      );
    }
    const responseMode = result.response_mode;
    if (
      responseMode !== undefined &&
      responseMode !== "delta" &&
      responseMode !== "snapshot"
    ) {
      throw storeError(
        "logic bridge response_mode is malformed",
        MALFORMED_LOGIC_RESULT_CODE,
      );
    }
    let state: Record<string, unknown> | null = null;
    if (includeSnapshot) {
      if (responseMode !== "snapshot" || !isRecord(result.state)) {
        throw storeError(
          "logic bridge snapshot was requested but the full state is missing",
          MALFORMED_LOGIC_RESULT_CODE,
        );
      }
      state = result.state;
    } else if (responseMode === "snapshot" && isRecord(result.state)) {
      state = result.state;
    }
    return {
      revision,
      beforeRevision:
        typeof beforeRevision === "string" ? beforeRevision : null,
      changed: [...changed],
      responseMode: responseMode ?? (includeSnapshot ? "snapshot" : "delta"),
      state,
    };
  }

  function logicMutationGuards(args: Record<string, unknown>): {
    expectedRevision: string | undefined;
    includeSnapshot: boolean;
  } {
    const expectedRevision = argOptString(args, "expected_revision");
    if (expectedRevision !== undefined && expectedRevision.length === 0) {
      throw invalidInput(
        "argument `expected_revision` must be a non-empty string",
      );
    }
    return {
      expectedRevision,
      includeSnapshot: argOptBoolean(args, "include_snapshot") ?? false,
    };
  }

  async function logicApplyCommand(
    args: Record<string, unknown>,
  ): Promise<Record<string, unknown>> {
    const logicalPath = argString(args, "logical_path");
    const commandJson = argString(args, "command_json");
    const { expectedRevision, includeSnapshot } = logicMutationGuards(args);
    const bridge = logicBridge("logic.apply_command");
    if (typeof bridge.logic_studio_apply_command !== "function") {
      throw storeError(
        "logic mutation not available on this gateway (logic_studio_apply_command)",
        EXPORT_NOT_AVAILABLE_CODE,
      );
    }
    const result = decodeLogicResult(
      await bridge.logic_studio_apply_command(
        logicalPath,
        commandJson,
        expectedRevision ?? null,
        includeSnapshot,
      ),
    );
    const accredited = accreditLogicEnvelope(
      "logic.apply_command",
      result,
      expectedRevision,
      includeSnapshot,
    );
    const assetId = result.asset_id;
    const logicalPathEcho = result.logical_path;
    if (
      typeof assetId !== "string" ||
      assetId.length === 0 ||
      typeof logicalPathEcho !== "string" ||
      logicalPathEcho.length === 0 ||
      typeof result.version !== "number" ||
      typeof result.node_count !== "number" ||
      typeof result.edge_count !== "number" ||
      !isRecord(result.inverse)
    ) {
      throw storeError(
        "logic bridge success carries no graph identity or inverse echo",
        MALFORMED_LOGIC_RESULT_CODE,
      );
    }
    if (accredited.state !== null) {
      const mismatch = logicSnapshotCommandMismatch(
        accredited.state,
        commandJson,
      );
      if (mismatch) {
        throw typedToolError(EFFECT_UNCONFIRMED_CODE, mismatch);
      }
      const nodes = accredited.state.nodes;
      const edges = accredited.state.edges;
      if (
        Array.isArray(nodes) &&
        Array.isArray(edges) &&
        (nodes.length !== result.node_count ||
          edges.length !== result.edge_count)
      ) {
        throw typedToolError(
          EFFECT_UNCONFIRMED_CODE,
          "logic result snapshot node/edge counts diverge from the effect echo",
        );
      }
    }
    const payload: Record<string, unknown> = {
      ok: true,
      tool: "logic.apply_command",
      asset_id: assetId,
      logical_path: logicalPathEcho,
      version: result.version,
      node_count: result.node_count,
      edge_count: result.edge_count,
      revision: accredited.revision,
      delta: {
        before_revision: accredited.beforeRevision,
        after_revision: accredited.revision,
        changed: accredited.changed,
      },
      response_mode: accredited.responseMode,
      inverse: result.inverse,
    };
    if (accredited.state !== null) payload.graph_state = accredited.state;
    return payload;
  }

  /**
   * Verify the post-command graph snapshot carries the applied
   * command's effect (AddNode present / RemoveNode absent /
   * ConnectPorts edge present); other commands are confirmed by
   * the revision delta alone. Unparseable command JSON cannot
   * reach here (Rust rejects it typed before any snapshot).
   */
  function logicSnapshotCommandMismatch(
    state: Record<string, unknown>,
    commandJson: string,
  ): string | null {
    let command: unknown;
    try {
      command = JSON.parse(commandJson);
    } catch {
      return null;
    }
    if (!isRecord(command)) return null;
    const nodes = Array.isArray(state.nodes) ? state.nodes : [];
    const edges = Array.isArray(state.edges) ? state.edges : [];
    const hasNode = (nodeId: unknown): boolean =>
      nodes.some((node) => isRecord(node) && node.node_id === nodeId);
    if (command.type === "AddNode") {
      if (!hasNode(command.node_id)) {
        return `logic result snapshot has no node '${String(command.node_id)}'`;
      }
    } else if (command.type === "RemoveNode") {
      if (hasNode(command.node_id)) {
        return `logic result snapshot still has node '${String(command.node_id)}'`;
      }
    } else if (command.type === "ConnectPorts") {
      const connected = edges.some(
        (edge) =>
          isRecord(edge) &&
          edge.from_node === command.from_node &&
          edge.from_port === command.from_port &&
          edge.to_node === command.to_node &&
          edge.to_port === command.to_port,
      );
      if (!connected) {
        return "logic result snapshot has no edge for the requested connection";
      }
    }
    return null;
  }

  async function logicValidate(
    args: Record<string, unknown>,
  ): Promise<Record<string, unknown>> {
    const logicalPath = argString(args, "logical_path");
    const bridge = logicBridge("logic.validate");
    if (typeof bridge.logic_studio_validate !== "function") {
      throw storeError(
        "logic validation not available on this gateway (logic_studio_validate)",
        EXPORT_NOT_AVAILABLE_CODE,
      );
    }
    const result = decodeLogicResult(
      await bridge.logic_studio_validate(logicalPath),
    );
    if (typeof result.ok !== "boolean") {
      throw storeError(
        "logic bridge result has no `ok` flag",
        MALFORMED_LOGIC_RESULT_CODE,
      );
    }
    if (!result.ok) throw typedLogicError(result.error);
    if (
      typeof result.logical_path !== "string" ||
      result.logical_path.length === 0 ||
      typeof result.asset_id !== "string" ||
      result.asset_id.length === 0 ||
      typeof result.valid !== "boolean" ||
      !Array.isArray(result.issues) ||
      !result.issues.every(
        (issue) =>
          isRecord(issue) &&
          typeof issue.code === "string" &&
          typeof issue.message === "string",
      )
    ) {
      throw storeError(
        "logic validation result is malformed",
        MALFORMED_LOGIC_RESULT_CODE,
      );
    }
    if (result.valid !== (result.issues.length === 0)) {
      throw storeError(
        "logic validation valid flag diverges from its issues list",
        MALFORMED_LOGIC_RESULT_CODE,
      );
    }
    return {
      ok: true,
      tool: "logic.validate",
      logical_path: result.logical_path,
      asset_id: result.asset_id,
      valid: result.valid,
      issues: result.issues,
    };
  }

  async function logicBind(
    args: Record<string, unknown>,
  ): Promise<Record<string, unknown>> {
    const entityId = argString(args, "entity_id");
    const logicalPath = argString(args, "logical_path");
    const expectedSceneId = argOptString(args, "expected_scene_id");
    if (expectedSceneId !== undefined && expectedSceneId.length === 0) {
      throw invalidInput(
        "argument `expected_scene_id` must be a non-empty string",
      );
    }
    const { expectedRevision, includeSnapshot } = logicMutationGuards(args);
    const bridge = logicBridge("logic.bind");
    if (typeof bridge.logic_studio_bind !== "function") {
      throw storeError(
        "logic bind not available on this gateway (logic_studio_bind)",
        EXPORT_NOT_AVAILABLE_CODE,
      );
    }
    const result = decodeLogicResult(
      await bridge.logic_studio_bind(
        entityId,
        logicalPath,
        expectedSceneId ?? null,
        expectedRevision ?? null,
        includeSnapshot,
      ),
    );
    const accredited = accreditLogicEnvelope(
      "logic.bind",
      result,
      expectedRevision,
      includeSnapshot,
    );
    const sceneId = result.scene_id;
    const component = isRecord(result.component) ? result.component : null;
    const values =
      component && isRecord(component.values) ? component.values : null;
    if (
      typeof sceneId !== "string" ||
      sceneId.length === 0 ||
      result.entity_id !== entityId ||
      !component ||
      component.type_id !== "editor.LogicBinding" ||
      !values ||
      typeof values.asset_id !== "string" ||
      values.asset_id.length === 0 ||
      typeof values.version !== "number" ||
      (result.previous_component !== null &&
        result.previous_component !== undefined &&
        !isRecord(result.previous_component))
    ) {
      throw storeError(
        "logic bridge success carries no binding echo",
        MALFORMED_LOGIC_RESULT_CODE,
      );
    }
    if (accredited.state !== null) {
      const entities = Array.isArray(accredited.state.entities)
        ? accredited.state.entities
        : [];
      const entity = entities.find(
        (candidate) => isRecord(candidate) && candidate.id === entityId,
      );
      const components =
        isRecord(entity) && Array.isArray(entity.components)
          ? entity.components
          : [];
      const binding = components.find(
        (candidate) =>
          isRecord(candidate) && candidate.type_id === "editor.LogicBinding",
      );
      const bindingValues =
        isRecord(binding) && isRecord(binding.values) ? binding.values : null;
      if (
        !bindingValues ||
        bindingValues.asset_id !== values.asset_id ||
        bindingValues.version !== values.version
      ) {
        throw typedToolError(
          EFFECT_UNCONFIRMED_CODE,
          `logic result snapshot entity '${entityId}' does not carry the requested binding`,
        );
      }
    }
    const payload: Record<string, unknown> = {
      ok: true,
      tool: "logic.bind",
      scene_id: sceneId,
      entity_id: entityId,
      revision: accredited.revision,
      delta: {
        before_revision: accredited.beforeRevision,
        after_revision: accredited.revision,
        changed: accredited.changed,
      },
      response_mode: accredited.responseMode,
      component,
      previous_component:
        result.previous_component === undefined
          ? null
          : result.previous_component,
    };
    if (accredited.state !== null) payload.scene_state = accredited.state;
    return payload;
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
    "entity.templates": async () => entityTemplates(),
    "entity.reparent": entityReparent,
    "component.add": componentAdd,
    "component.remove": componentRemove,
    "component.set_field": componentSetField,
    "component.set_field_multiple": componentSetFieldMultiple,
    "component.schemas": async () => componentSchemas(),
    // TASK-794 rig lane (open graphic session, Rust rig bridge).
    "rig.get": async (args) => rigGet(args),
    "rig.set_instance_bone_rotation": rigSetInstanceBoneRotation,
    "rig.edit_clip_rotation_key": rigEditClipRotationKey,
    // TASK-796 guarded level lane (focused Scene Asset, Rust domain).
    "asset.open": assetOpen,
    "asset.create_tile_layer": assetCreateTileLayer,
    "asset.paint_tile": assetPaintTile,
    "asset.erase_tile": assetEraseTile,
    // TASK-795 guarded animation lane (open graphic session, Rust domain).
    "anim.clip_list": animClipList,
    "anim.clip_upsert": animClipUpsert,
    "anim.marker_add": animMarkerAdd,
    "anim.assign": animAssign,
    // TASK-797 guarded logic lane (focused graph + scene, Rust domain).
    "logic.open": logicOpen,
    "logic.validate": logicValidate,
    "logic.apply_command": logicApplyCommand,
    "logic.bind": logicBind,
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
      "Create an entity in the open document through the session dispatcher; visible immediately and undoable. The server generates the entity id (GUI-parity scheme) and returns it. Pass `template` to start from a canonical Rust-resolved template (entity.templates lists them); it is mutually exclusive with `components`.",
    inputSchema: {
      type: "object",
      properties: {
        name: { type: "string" },
        components: { type: "array" },
        template: { type: "string", enum: ["empty", "visible"] },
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
  "entity.templates": {
    description:
      "List the canonical entity creation templates (composition and schema defaults resolved in Rust) usable with entity.create template.",
    inputSchema: { type: "object", properties: {} },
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
  // TASK-794 rig lane: bounded read + two guarded mutations over the
  // open graphic session (no path argument — the session is the scope).
  "rig.get": {
    description:
      "Read the rig studio state of the open graphic session (TASK-794): bounded RigInfo summary (rig revision, bone/skin/clip/definition/instance ids, selected instance) plus scene identity. A scene without a rig answers rig_revision:null and empty lists. No path argument — the open session is the scope; pass its scene_id as expected_scene_id and rig_revision as expected_revision to guarded rig mutations.",
    inputSchema: { type: "object", properties: {} },
  },
  "rig.set_instance_bone_rotation": {
    description:
      "Set a bone rotation (radians) on one rig instance in the open graphic session through the shared Rust rig service (same domain as GUI/CLI/MCP). expected_revision is the rig revision from rig.get (CAS: stale -> typed revision_conflict, nothing mutated); expected_scene_id is the scene_id from rig.get (changed session -> typed session_changed, nothing mutated). include_snapshot returns the full next rig state as rig_state; the result is accredited only when its own delta/snapshot confirms the requested rotation.",
    inputSchema: {
      type: "object",
      properties: {
        instance_id: { type: "string" },
        bone: { type: "string" },
        rotation_rad: { type: "number" },
        snap_rad: { type: "number" },
        expected_revision: { type: "string" },
        expected_scene_id: { type: "string" },
        include_snapshot: { type: "boolean" },
      },
      required: ["instance_id", "bone", "rotation_rad"],
    },
  },
  "rig.edit_clip_rotation_key": {
    description:
      "Edit one rotation key of a clip track on the selected rig instance in the open graphic session through the shared Rust rig service (same domain as GUI/CLI/MCP). expected_revision is the rig revision from rig.get (CAS: stale -> typed revision_conflict, nothing mutated); expected_scene_id is the scene_id from rig.get (changed session -> typed session_changed, nothing mutated). include_snapshot returns the full next rig state as rig_state; the result is accredited only when its own delta/snapshot confirms the requested key value.",
    inputSchema: {
      type: "object",
      properties: {
        clip_name: { type: "string" },
        bone: { type: "string" },
        key_index: { type: "integer", minimum: 0 },
        rotation_rad: { type: "number" },
        expected_revision: { type: "string" },
        expected_scene_id: { type: "string" },
        include_snapshot: { type: "boolean" },
      },
      required: ["clip_name", "bone", "key_index", "rotation_rad"],
    },
  },
  // TASK-796 guarded level lane: the four level tools derived from
  // their passports' WebMcp surface run on the open graphic session
  // through the Rust level bridge (same AssetCommand domain as
  // GUI/MCP).
  "asset.open": {
    description:
      "Open a level asset (logical_path) in the graphic session through Rust catalog resolution and the existing OPFS open path; returns the focused asset summary (identity, layers, tile layers) and its session revision. Unknown path -> typed not_found naming the store path (same as MCP).",
    inputSchema: {
      type: "object",
      properties: { logical_path: { type: "string" } },
      required: ["logical_path"],
    },
  },
  "asset.create_tile_layer": {
    description:
      "Create an empty TileLayer on a level asset already focused in the graphic session through the shared Rust AssetCommand domain (same contract as GUI/CLI/MCP). logical_path must name the focused asset (another asset focused -> typed session_changed, nothing mutated); expected_revision is the revision from asset.open (stale -> typed revision_conflict, nothing mutated); grid_width/grid_height default to 50x50; include_snapshot returns the full next document as asset_state; the result is accredited only when its own delta/echo/snapshot confirm the new layer.",
    inputSchema: {
      type: "object",
      properties: {
        logical_path: { type: "string" },
        layer_id: { type: "string" },
        name: { type: "string" },
        tileset_id: { type: "string" },
        grid_width: { type: "integer", minimum: 0 },
        grid_height: { type: "integer", minimum: 0 },
        expected_revision: { type: "string" },
        include_snapshot: { type: "boolean" },
      },
      required: ["logical_path", "layer_id", "name", "tileset_id"],
    },
  },
  "asset.paint_tile": {
    description:
      "Paint one tile on a TileLayer of the level asset focused in the graphic session through the shared Rust AssetCommand domain (same contract as GUI/CLI/MCP). logical_path must name the focused asset (typed session_changed otherwise, nothing mutated); expected_revision is the revision from asset.open (stale -> typed revision_conflict, nothing mutated); include_snapshot returns the full next document as asset_state; the result is accredited only when its own delta/cell echo/snapshot show the requested tile at (x, y).",
    inputSchema: {
      type: "object",
      properties: {
        logical_path: { type: "string" },
        layer_id: { type: "string" },
        x: { type: "integer" },
        y: { type: "integer" },
        tileset_id: { type: "string" },
        local_index: { type: "integer", minimum: 0 },
        expected_revision: { type: "string" },
        include_snapshot: { type: "boolean" },
      },
      required: [
        "logical_path",
        "layer_id",
        "x",
        "y",
        "tileset_id",
        "local_index",
      ],
    },
  },
  "asset.erase_tile": {
    description:
      "Erase one tile from a TileLayer of the level asset focused in the graphic session through the shared Rust AssetCommand domain (same contract as GUI/CLI/MCP). logical_path must name the focused asset (typed session_changed otherwise, nothing mutated); expected_revision is the revision from asset.open (stale -> typed revision_conflict, nothing mutated); include_snapshot returns the full next document as asset_state; the result is accredited only when its own delta/cell echo/snapshot show the cell empty.",
    inputSchema: {
      type: "object",
      properties: {
        logical_path: { type: "string" },
        layer_id: { type: "string" },
        x: { type: "integer" },
        y: { type: "integer" },
        expected_revision: { type: "string" },
        include_snapshot: { type: "boolean" },
      },
      required: ["logical_path", "layer_id", "x", "y"],
    },
  },
  // TASK-795 guarded animation lane: the four animation tools
  // derived from their passports' WebMcp surface run on the open
  // graphic session through the Rust animation bridge (same model
  // clip operations as GUI/CLI/MCP). No `path` argument — the open
  // session is the scope, as on the rig lane.
  "anim.clip_list": {
    description:
      "List the sprite animation clips of the open graphic session (TASK-795): scene identity, document revision and full clip definitions (frames, duration, loop, markers), same shapes CLI/MCP return. No path argument — the open session is the scope; pass its scene_id as expected_scene_id and revision as expected_revision to guarded anim mutations. clip_remove, clip_rename and marker_remove stay on the GUI/CLI/MCP channel.",
    inputSchema: {
      type: "object",
      properties: { expected_scene_id: { type: "string" } },
    },
  },
  "anim.clip_upsert": {
    description:
      "Create or replace one sprite animation clip in the open graphic session through the shared Rust model clip domain (same contract as GUI/CLI/MCP; `clip` is a full AnimationClip object). expected_scene_id is the scene_id from anim.clip_list (changed session -> typed session_changed, nothing mutated); expected_revision is its revision (stale -> typed revision_conflict, nothing mutated); include_snapshot returns the full next document as scene_state; the result is accredited only when its own delta/clip echo/snapshot confirm the stored definition. Renaming a shared clip is upserting its definition under the new name and re-assigning its entities with anim.assign.",
    inputSchema: {
      type: "object",
      properties: {
        clip: { type: "object" },
        expected_scene_id: { type: "string" },
        expected_revision: { type: "string" },
        include_snapshot: { type: "boolean" },
      },
      required: ["clip"],
    },
  },
  "anim.marker_add": {
    description:
      "Add one timed marker to a sprite animation clip in the open graphic session through the shared Rust model clip domain (same contract as GUI/CLI/MCP). expected_scene_id is the scene_id from anim.clip_list (typed session_changed otherwise, nothing mutated); expected_revision is its revision (stale -> typed revision_conflict, nothing mutated); the marker must sit inside the clip cycle (typed invalid_input otherwise); include_snapshot returns the full next document as scene_state; the result is accredited only when its own delta/marker echo/snapshot confirm the added marker.",
    inputSchema: {
      type: "object",
      properties: {
        clip_name: { type: "string" },
        name: { type: "string" },
        elapsed_ms: { type: "integer", minimum: 0 },
        expected_scene_id: { type: "string" },
        expected_revision: { type: "string" },
        include_snapshot: { type: "boolean" },
      },
      required: ["clip_name", "name", "elapsed_ms"],
    },
  },
  "anim.assign": {
    description:
      "Assign a sprite animation clip to an entity's editor.Sprite2D binding in the open graphic session through the shared Rust model domain (same contract as GUI/CLI/MCP); omit clip_name to clear the binding. auto_play defaults to true and is written with the clip (cleared with it). expected_scene_id is the scene_id from anim.clip_list (typed session_changed otherwise, nothing mutated); expected_revision is its revision (stale -> typed revision_conflict, nothing mutated); include_snapshot returns the full next document as scene_state; the result is accredited only when its own delta/binding echo/snapshot confirm the written binding.",
    inputSchema: {
      type: "object",
      properties: {
        entity_id: { type: "string" },
        clip_name: { type: "string" },
        auto_play: { type: "boolean" },
        expected_scene_id: { type: "string" },
        expected_revision: { type: "string" },
        include_snapshot: { type: "boolean" },
      },
      required: ["entity_id"],
    },
  },
  // TASK-797 guarded logic lane: the four logic tools derived from
  // their passports' WebMcp surface run on the open graphic session
  // through the Rust logic bridge (same LogicCommand domain as
  // GUI/MCP).
  "logic.open": {
    description:
      "Open a logic graph (logical_path) in the graphic session through Rust catalog resolution and the existing OPFS open path; returns the focused graph summary (identity, version, node/edge counts), its graph revision, and the open scene identity + scene revision. Unknown path -> typed not_found naming the store path (same as MCP).",
    inputSchema: {
      type: "object",
      properties: { logical_path: { type: "string" } },
      required: ["logical_path"],
    },
  },
  "logic.validate": {
    description:
      "Validate the logic graph focused in the graphic session (logical_path must name it, else typed session_changed) with the model's validation registry — the same issues the Logic Graph editor and CLI/MCP report. Read-only; valid is true exactly when issues is empty.",
    inputSchema: {
      type: "object",
      properties: { logical_path: { type: "string" } },
      required: ["logical_path"],
    },
  },
  "logic.apply_command": {
    description:
      'Apply one model LogicCommand JSON (command_json, e.g. {"type":"AddNode",...}) to the logic graph focused in the graphic session through the shared Rust domain (same contract as GUI/CLI/MCP; the inverse is recorded in the session log). logical_path must name the focused graph (typed session_changed otherwise, nothing mutated); expected_revision is the graph revision from logic.open (stale -> typed revision_conflict, nothing mutated); include_snapshot returns the full next graph as graph_state; the result is accredited only when its own delta/inverse/snapshot confirm the command\'s effect.',
    inputSchema: {
      type: "object",
      properties: {
        logical_path: { type: "string" },
        command_json: { type: "string" },
        expected_revision: { type: "string" },
        include_snapshot: { type: "boolean" },
      },
      required: ["logical_path", "command_json"],
    },
  },
  "logic.bind": {
    description:
      "Bind the logic graph focused in the graphic session (logical_path must name it, else typed session_changed) to one entity of the open scene through the shared Rust domain (writes editor.LogicBinding {asset_id, version}, same projection as GUI/CLI/MCP). expected_scene_id is the scene_id from logic.open (changed session -> typed session_changed, nothing mutated); expected_revision is that call's scene_revision (stale -> typed revision_conflict, nothing mutated); include_snapshot returns the full next scene as scene_state; the result is accredited only when its own delta/component echo/snapshot confirm the binding on the requested entity.",
    inputSchema: {
      type: "object",
      properties: {
        entity_id: { type: "string" },
        logical_path: { type: "string" },
        expected_scene_id: { type: "string" },
        expected_revision: { type: "string" },
        include_snapshot: { type: "boolean" },
      },
      required: ["entity_id", "logical_path"],
    },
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
