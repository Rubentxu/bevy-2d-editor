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
 *     `EditorGateway.getSceneSnapshot()` / the bridge schema list —
 *     the document the GUI shows.
 *   - Writes (entity/component authoring) go through
 *     `EditorGateway.dispatchCommand()`, the same dispatcher and
 *     Rust operation log the GUI uses, so a tool edit is visible
 *     immediately and undoable through the same history
 *     (`scene.undo` calls the same bridge `undo` the keyboard
 *     shortcut uses).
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
 * while registered is a no-op — so mount/unmount cycles cannot
 * double-register. Registration failures roll back and degrade
 * to the plain GUI instead of throwing.
 *
 * Support detection is deliberately tolerant: `isSupported()` is
 * false unless a `modelContext.registerTool` function exists,
 * `register()` then registers nothing and returns false, and
 * neither path ever throws — an incompatible browser keeps the
 * plain GUI and the TASK-174 SDK remains the agent path.
 */

import type { DispatchResult, ReadResult } from "./EditorGateway";
import { WEBMCP_CATALOG } from "./webmcp-catalog";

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
  getSceneSnapshot(): Promise<ReadResult<unknown>>;
  getSceneRevision(): Promise<string | null>;
  dispatchCommand(envelope: unknown): Promise<DispatchResult>;
  bridge: {
    undo?: () => Promise<string> | string;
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

function storeError(message: string): ToolError {
  return new ToolError("store_error", message);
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

function asDocument(value: unknown): SessionDocument | null {
  if (value === null || typeof value !== "object") return null;
  const doc = value as Partial<SessionDocument>;
  return {
    version: typeof doc.version === "string" ? doc.version : "",
    scene_id: typeof doc.scene_id === "string" ? doc.scene_id : "",
    name: typeof doc.name === "string" ? doc.name : "",
    entities: Array.isArray(doc.entities) ? doc.entities : [],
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
 * Map a Rust dispatcher rejection onto the TASK-176 semantic codes:
 * unknown-entity/not-found rejections stay `not_found`, every other
 * refusal (cycle, validation, …) is `invalid_input`.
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
  let registered = false;
  let controllers: AbortController[] = [];
  let abortables: Array<{ abort: () => void }> = [];

  async function openDocument(): Promise<{
    doc: SessionDocument;
    revision: string | null;
  }> {
    const snapshot = await deps.gateway.getSceneSnapshot();
    if (!snapshot.ok) {
      throw storeError(`scene snapshot read failed: ${snapshot.error}`);
    }
    if (snapshot.value === null || snapshot.value === undefined) {
      throw notFound("no scene document is open in the graphic session");
    }
    const doc = asDocument(snapshot.value);
    if (!doc) {
      throw storeError("scene snapshot is not a document object");
    }
    const revision = await deps.gateway.getSceneRevision();
    return { doc, revision };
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

  async function dispatch(
    tool: string,
    command: Record<string, unknown>,
  ): Promise<Record<string, unknown>> {
    const envelope = {
      command,
      metadata: { authorship: "agent:webmcp", timestamp: now() },
    };
    const result = await deps.gateway.dispatchCommand(envelope);
    if (result.error) {
      throw new ToolError(dispatchErrorCode(result.error), result.error);
    }
    const revision = await deps.gateway.getSceneRevision();
    return {
      ok: true,
      tool,
      revision,
      inverse_available: result.inverse !== undefined,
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
    const matched = WEBMCP_CATALOG.filter(
      (entry) =>
        (api === undefined || entry.api === api) &&
        (needle === "" ||
          entry.passportId.toLowerCase().includes(needle) ||
          entry.toolName.toLowerCase().includes(needle)),
    );
    const { items, nextOffset } = pageOf(matched, offset, limit);
    return {
      ok: true,
      tool: "discover",
      total: matched.length,
      limit,
      items: items.map(catalogItem),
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
    if (!entry) {
      throw notFound(`capability not found: ${id}`);
    }
    return {
      ok: true,
      tool: "describe",
      ...catalogItem(entry),
      description: EXECUTOR_META[entry.toolName]?.description ?? "",
      webmcp_tool: entry.toolName,
    };
  }

  async function capabilitiesList(
    args: Record<string, unknown>,
  ): Promise<Record<string, unknown>> {
    const limit = argLimit(args, DEFAULT_DISCOVER_LIMIT);
    const offset = argOffset(args, "cursor");
    const { items, nextOffset } = pageOf(WEBMCP_CATALOG, offset, limit);
    return {
      ok: true,
      tool: "capabilities.list",
      total: WEBMCP_CATALOG.length,
      limit,
      items: items.map(catalogItem),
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
    const payload = await dispatch("entity.create", {
      type: "CreateEntity",
      id: entityId,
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
      type: "RenameEntity",
      entity_id: entityId,
      new_name: newName,
    });
    return { ...payload, entity_id: entityId };
  }

  async function entityDelete(
    args: Record<string, unknown>,
  ): Promise<Record<string, unknown>> {
    const entityId = argString(args, "entity_id");
    const payload = await dispatch("entity.delete", {
      type: "DeleteEntity",
      id: entityId,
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
    const command: Record<string, unknown> = {
      type: "ReparentEntity",
      entity_id: entityId,
    };
    if (newParent !== undefined && newParent !== "") {
      command.new_parent = newParent;
    }
    const payload = await dispatch("entity.reparent", command);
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
      type: "AddComponent",
      entity_id: entityId,
      type_id: typeId,
      values,
    });
    return { ...payload, entity_id: entityId, type_id: typeId };
  }

  async function componentRemove(
    args: Record<string, unknown>,
  ): Promise<Record<string, unknown>> {
    const entityId = argString(args, "entity_id");
    const typeId = argString(args, "type_id");
    const payload = await dispatch("component.remove", {
      type: "RemoveComponent",
      entity_id: entityId,
      type_id: typeId,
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
      type: "SetComponentField",
      entity_id: entityId,
      type_id: typeId,
      field_path: fieldPath,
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
      type: "SetComponentFieldOnMultiple",
      entity_ids: entityIds,
      type_id: typeId,
      field_path: fieldPath,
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
      );
    }
    const result = await run(flow);
    if (!result.ok) {
      throw storeError(`playground flow failed: ${result.error}`);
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
      );
    }
    const result = await read();
    if (!result.ok) {
      throw storeError(`playground snapshot read failed: ${result.error}`);
    }
    return {
      ok: true,
      tool: "playground.snapshot",
      ...(result.value as Record<string, unknown>),
    };
  }

  async function sceneUndo(): Promise<Record<string, unknown>> {
    const undo = deps.gateway.bridge?.undo;
    if (!undo) {
      throw storeError("undo export not available on the session bridge");
    }
    try {
      await undo();
    } catch (error) {
      throw storeError(error instanceof Error ? error.message : String(error));
    }
    const { doc, revision } = await openDocument();
    return {
      ok: true,
      tool: "scene.undo",
      ...sceneSummary(doc, revision),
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
  // (descriptor count must equal catalog count).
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

  function rollback(): void {
    for (const controller of controllers) {
      try {
        controller.abort();
      } catch {
        // Best-effort cleanup only.
      }
    }
    for (const handle of abortables) {
      try {
        handle.abort();
      } catch {
        // Best-effort cleanup only.
      }
    }
    controllers = [];
    abortables = [];
    registered = false;
  }

  return {
    isSupported: () => modelContext !== null,
    tools: () => [...descriptors],
    register(): boolean {
      if (!modelContext) return false;
      if (registered) return true;
      try {
        for (const tool of descriptors) {
          const controller = new AbortController();
          controllers.push(controller);
          const returned = modelContext.registerTool(tool, {
            signal: controller.signal,
          });
          if (
            returned !== null &&
            typeof returned === "object" &&
            typeof (returned as { then?: unknown }).then === "function"
          ) {
            // Chromium returns a promise: a late rejection (e.g. a
            // duplicate name racing an async unregistration) rolls
            // the whole registration back to the GUI fallback.
            (returned as Promise<unknown>).catch(() => {
              rollback();
            });
          } else if (
            returned !== null &&
            typeof returned === "object" &&
            typeof (returned as { abort?: unknown }).abort === "function"
          ) {
            abortables.push(returned as { abort: () => void });
          }
        }
        registered = true;
        return true;
      } catch {
        rollback();
        return false;
      }
    },
    dispose(): void {
      rollback();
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
};
