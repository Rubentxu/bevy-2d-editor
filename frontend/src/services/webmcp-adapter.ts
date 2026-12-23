/**
 * WebMCP browser adapter with graphic-session parity (TASK-180, A10).
 *
 * WebMCP is the experimental browser surface (`navigator.modelContext`)
 * that lets a page register agent-callable tools directly. This adapter
 * registers the TASK-176 tool vocabulary (`discover` / `describe` /
 * `inspect` plus bounded `scene.*` operations) against the *open*
 * graphic session instead of the stdio server's filesystem store:
 *
 *   - Reads (`inspect`, `scene.get`) go through
 *     `EditorGateway.getSceneSnapshot()` — the document the GUI shows.
 *   - Writes (`scene.rename_entity`, `scene.set_component_field`) go
 *     through `EditorGateway.dispatchCommand()`, the same dispatcher
 *     and Rust operation log the GUI uses, so a tool edit is visible
 *     immediately (the engine bridge emits `SCENE_CHANGED_EVENT`) and
 *     undoable through the same history (`scene.undo` calls the same
 *     bridge `undo` the keyboard shortcut uses).
 *   - The stdio-only operations (`scene.create` / `scene.save` /
 *     `scene.list`, paths inside an authorized project directory)
 *     have no graphic-session analogue and stay with TASK-176/TASK-174.
 *
 * Response and error shapes mirror `editor-mcp-server` (TASK-176):
 * success `{ ok: true, tool, ... }`, failure
 * `{ ok: false, tool, error: { code, message } }` with the same
 * semantic codes (`not_found`, `invalid_input`, `store_error`).
 * Responses are bounded (paginated entity pages, never whole-scene
 * dumps) exactly like the stdio server.
 *
 * Support detection is deliberately tolerant: WebMCP is experimental
 * and absent from most browsers shipped today. `isSupported()` is
 * false unless `navigator.modelContext.registerTool` is a function,
 * `register()` then registers nothing and returns false, and neither
 * path ever throws — an incompatible browser keeps the plain GUI and
 * the TASK-174 SDK remains the agent path. Registration failures
 * (partial or total) roll back and degrade the same way.
 *
 * The WebMCP types below are the minimal local contract this adapter
 * needs (`registerTool` + tool descriptor + text-content result); they
 * are not a claim about any specific browser build's exact shape, and
 * unknown `registerTool` return values are tolerated (an
 * AbortController-like `{ abort() }` is kept for `dispose()`).
 */

import type { DispatchResult, ReadResult } from "./EditorGateway";

/** One text content part of a WebMCP tool result. */
export interface WebMcpContentPart {
  type: "text";
  text: string;
}

/** Result returned by a WebMCP tool `execute`. */
export interface WebMcpToolResult {
  content: WebMcpContentPart[];
}

/** Tool descriptor handed to `navigator.modelContext.registerTool`. */
export interface WebMcpToolDescriptor {
  name: string;
  description: string;
  inputSchema: Record<string, unknown>;
  execute: (args: Record<string, unknown>) => Promise<WebMcpToolResult>;
}

/** Minimal `navigator.modelContext` surface the adapter relies on. */
export interface ModelContextLike {
  registerTool: (tool: WebMcpToolDescriptor) => unknown;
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
  } | null;
}

export interface WebMcpAdapterDeps {
  gateway: WebMcpGatewayLike;
  /**
   * Model-context surface to register on. `undefined` auto-detects
   * from `navigator`; `null` forces the unsupported path (fallback).
   */
  modelContext?: ModelContextLike | null;
  /** Live selection getter for `inspect` context; omit when unknown. */
  getSelection?: () => WebMcpSelectionContext | null;
  /** Timestamp source for command-envelope metadata (tests pin it). */
  now?: () => number;
}

export interface WebMcpAdapter {
  /** True only when a usable `modelContext.registerTool` exists. */
  isSupported(): boolean;
  /**
   * Register all session tools. Returns false (registering nothing)
   * when WebMCP is unsupported or registration fails; never throws.
   */
  register(): boolean;
  /** Abort any registration handles the browser returned, if any. */
  dispose(): void;
  /** The exact descriptors `register()` hands to `registerTool`. */
  tools(): WebMcpToolDescriptor[];
}

/** Default page size for `discover` (TASK-176 parity). */
const DEFAULT_DISCOVER_LIMIT = 20;
/** Hard page-size cap for `discover` and `inspect` (TASK-176 parity). */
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

interface CapabilityEntry {
  id: string;
  api: string;
  operation: string;
  status: "available";
  adapter: string;
  description: string;
}

/**
 * Session tool catalog for `discover`/`describe`. Mirrors the TASK-176
 * `editor-mcp.*` inventory entries; `adapter` is `frontend` because
 * these run in the browser session, not the stdio server.
 */
const SESSION_CAPABILITIES: CapabilityEntry[] = [
  {
    id: "editor-webmcp.discover",
    api: "editor-webmcp",
    operation: "discover",
    status: "available",
    adapter: "frontend",
    description:
      "Discover graphic-session tools from this adapter's catalog, with optional query/api/status filters and offset pagination.",
  },
  {
    id: "editor-webmcp.describe",
    api: "editor-webmcp",
    operation: "describe",
    status: "available",
    adapter: "frontend",
    description:
      "Describe one session tool by id, api.operation, or bare tool name.",
  },
  {
    id: "editor-webmcp.inspect",
    api: "editor-webmcp",
    operation: "inspect",
    status: "available",
    adapter: "frontend",
    description:
      "Inspect the open scene document: metadata, a bounded page of entities, revision, and selection context when available.",
  },
  {
    id: "editor-webmcp.scene.get",
    api: "editor-webmcp",
    operation: "scene.get",
    status: "available",
    adapter: "frontend",
    description:
      "Get open-scene metadata (revision, id, name, version, entity count) without the document body.",
  },
  {
    id: "editor-webmcp.scene.rename_entity",
    api: "editor-webmcp",
    operation: "scene.rename_entity",
    status: "available",
    adapter: "frontend",
    description:
      "Rename an entity in the open document through the session dispatcher (visible immediately, undoable).",
  },
  {
    id: "editor-webmcp.scene.set_component_field",
    api: "editor-webmcp",
    operation: "scene.set_component_field",
    status: "available",
    adapter: "frontend",
    description:
      "Set one dotted field of a component on an entity in the open document through the session dispatcher.",
  },
  {
    id: "editor-webmcp.scene.undo",
    api: "editor-webmcp",
    operation: "scene.undo",
    status: "available",
    adapter: "frontend",
    description:
      "Undo the last scene operation in the shared session history (the same undo the GUI exposes).",
  },
];

/**
 * Detect a usable WebMCP `modelContext` on `nav` (default: the global
 * `navigator`). Returns null when WebMCP is absent or `registerTool`
 * is not callable — the unsupported/fallback case. Never throws.
 */
export function detectModelContext(
  nav: { modelContext?: unknown } | null | undefined = defaultNavigator(),
): ModelContextLike | null {
  try {
    const candidate = nav?.modelContext as
      Partial<ModelContextLike> | undefined;
    if (candidate && typeof candidate.registerTool === "function") {
      return candidate as ModelContextLike;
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

/** Create a WebMCP adapter over one graphic session (one gateway). */
export function createWebMcpAdapter(deps: WebMcpAdapterDeps): WebMcpAdapter {
  const modelContext =
    deps.modelContext === undefined ? detectModelContext() : deps.modelContext;
  const now = deps.now ?? Date.now;
  let registered = false;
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

  /** Scene summary fields shared by the success envelopes (TASK-176 parity, minus stored-bytes fields the session does not have). */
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
    const matched = SESSION_CAPABILITIES.filter(
      (entry) =>
        (api === undefined || entry.api === api) &&
        (needle === "" ||
          entry.id.toLowerCase().includes(needle) ||
          entry.operation.toLowerCase().includes(needle) ||
          entry.description.toLowerCase().includes(needle)),
    );
    const { items, nextOffset } = pageOf(matched, offset, limit);
    return {
      ok: true,
      tool: "discover",
      total: matched.length,
      limit,
      items: items.map(({ description: _description, ...item }) => item),
      next_cursor: nextOffset === null ? null : String(nextOffset),
    };
  }

  function describe(args: Record<string, unknown>): Record<string, unknown> {
    const id = argString(args, "id");
    const entry = SESSION_CAPABILITIES.find(
      (candidate) =>
        candidate.id === id ||
        `${candidate.api}.${candidate.operation}` === id ||
        candidate.operation === id,
    );
    if (!entry) {
      throw notFound(`capability not found: ${id}`);
    }
    return {
      ok: true,
      tool: "describe",
      id: entry.id,
      api: entry.api,
      operation: entry.operation,
      status: entry.status,
      adapter: entry.adapter,
      description: entry.description,
      webmcp_tool: entry.operation,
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
      entities: items.map((entity) => ({
        id: entity.id,
        name: entity.name,
        component_count: entity.components?.length ?? 0,
      })),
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

  async function sceneRenameEntity(
    args: Record<string, unknown>,
  ): Promise<Record<string, unknown>> {
    const entityId = argString(args, "entity_id");
    const newName = argString(args, "new_name");
    const payload = await dispatch("scene.rename_entity", {
      type: "RenameEntity",
      entity_id: entityId,
      new_name: newName,
    });
    return { ...payload, entity_id: entityId };
  }

  async function sceneSetComponentField(
    args: Record<string, unknown>,
  ): Promise<Record<string, unknown>> {
    const entityId = argString(args, "entity_id");
    const typeId = argString(args, "type_id");
    const fieldPath = argString(args, "field_path");
    if (!("value" in args) || args.value === undefined) {
      throw invalidInput("argument `value` is required");
    }
    const payload = await dispatch("scene.set_component_field", {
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

  function wrap(
    name: string,
    run: (args: Record<string, unknown>) => Promise<Record<string, unknown>>,
  ): WebMcpToolDescriptor["execute"] {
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

  const descriptors: WebMcpToolDescriptor[] = [
    {
      name: "discover",
      description:
        "Discover graphic-session tools (TASK-176 parity) over the open editor session, with optional query/api/status filters and offset pagination.",
      inputSchema: {
        type: "object",
        properties: {
          query: { type: "string" },
          api: { type: "string" },
          status: {
            type: "string",
            enum: ["available", "ui-only", "not-implemented"],
          },
          limit: { type: "integer", minimum: 1, maximum: MAX_PAGE_LIMIT },
          cursor: { type: "string" },
        },
      },
      execute: wrap("discover", discover),
    },
    {
      name: "describe",
      description:
        "Describe one session tool by id, api.operation, or bare tool name.",
      inputSchema: {
        type: "object",
        properties: { id: { type: "string" } },
        required: ["id"],
      },
      execute: wrap("describe", async (args) => describe(args)),
    },
    {
      name: "inspect",
      description:
        "Inspect the open scene document: metadata plus a bounded page of entities (limit/offset) and selection context when available. No path argument — the open document is the scope.",
      inputSchema: {
        type: "object",
        properties: {
          limit: { type: "integer", minimum: 1, maximum: MAX_PAGE_LIMIT },
          offset: { type: "integer", minimum: 0 },
        },
      },
      execute: wrap("inspect", inspect),
    },
    {
      name: "scene.get",
      description:
        "Get open-scene metadata (revision, id, name, version, entity count) without the document body.",
      inputSchema: { type: "object", properties: {} },
      execute: wrap("scene.get", async () => sceneGet()),
    },
    {
      name: "scene.rename_entity",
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
      execute: wrap("scene.rename_entity", sceneRenameEntity),
    },
    {
      name: "scene.set_component_field",
      description:
        "Set one dotted field of a component on an entity in the open document via the session dispatcher.",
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
      execute: wrap("scene.set_component_field", sceneSetComponentField),
    },
    {
      name: "scene.undo",
      description:
        "Undo the last scene operation in the shared session history (same undo as the GUI).",
      inputSchema: { type: "object", properties: {} },
      execute: wrap("scene.undo", async () => sceneUndo()),
    },
  ];

  function collectAbortable(value: unknown): void {
    if (
      value !== null &&
      typeof value === "object" &&
      typeof (value as { abort?: unknown }).abort === "function"
    ) {
      abortables.push(value as { abort: () => void });
    }
  }

  return {
    isSupported: () => modelContext !== null,
    tools: () => [...descriptors],
    register(): boolean {
      if (!modelContext || registered) return registered;
      try {
        for (const tool of descriptors) {
          collectAbortable(modelContext.registerTool(tool));
        }
        registered = true;
        return true;
      } catch {
        // Roll back partial registration; degrade to no WebMCP.
        for (const handle of abortables) {
          try {
            handle.abort();
          } catch {
            // Best-effort rollback only.
          }
        }
        abortables = [];
        registered = false;
        return false;
      }
    },
    dispose(): void {
      for (const handle of abortables) {
        try {
          handle.abort();
        } catch {
          // Best-effort cleanup only.
        }
      }
      abortables = [];
      registered = false;
    },
  };
}
