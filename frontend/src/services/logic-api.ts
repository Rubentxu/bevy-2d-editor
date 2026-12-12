/**
 * LogicApi — intent-level Logic Graph operations (TASK-18).
 *
 * This module is the typed seam between React components and the Rust
 * `*_logic_graph*` / `get_logic_graph` WASM bindings for ONE flow:
 * catalog list → open → read the active graph. Components express
 * intent (`logicApi.open(assetId)`, `logicApi.getActive()`) and never
 * see bridge names or raw JSON strings.
 *
 * Why a new file instead of extending `logic-graphs.ts`: following the
 * TASK-16 `scene-api.ts` precedent, the intent surface + typed errors
 * live apart from the legacy service, which keeps its existing
 * exported signatures as a façade delegating to this backend. Binding
 * and field-override operations stay in `logic-graphs.ts` untouched.
 *
 * Flow characterization (why open+getActive): real callers exist in
 * `useLogicGraph` and `useAppModeController` (`openLogicGraphAsset`)
 * and `RecipePicker`/`App` (`listLogicGraphAssets`); the roundtrip
 * crosses the WASM boundary for real — `open_logic_graph_asset` loads
 * the body from OPFS into the active graph slot and `get_logic_graph`
 * serializes it back (editor-bevy `lib.rs`).
 *
 * Error route (AC2), characterized from the Rust bindings — failures
 * are thrown as untyped JS *strings* (`JsValue::from_str`), never a
 * typed object like `scene_rename` (TASK-15):
 * - missing graph: `"Logic graph not found: {asset_id}"` (open)
 *   → `LogicGraphNotFoundError` (`code: "NOT_FOUND"`, `assetId`).
 * - no graph open: `"No logic graph open"` (getActive) resolves to
 *   `null`, preserving the legacy `getActiveLogicGraph` contract.
 * - invalid JSON: the legacy service parsed bridge strings with bare
 *   `JSON.parse` (list + getActive), leaking raw `SyntaxError`s; both
 *   sites now throw `LogicGraphInvalidJsonError`. A Rust-side body
 *   load failure surfaces as an *unprefixed* serde/OPFS string and is
 *   propagated unchanged (documented, unclassified) — it cannot be
 *   told apart from an I/O failure at this seam.
 * - behavior change vs legacy `getActiveLogicGraph`: it swallowed
 *   *every* failure (missing binding, invalid JSON, …) into `null`.
 *   `getActive()` here returns `null` only for "No logic graph open";
 *   invalid JSON and other failures now throw/readably propagate.
 *   The legacy export has no callers in `src`, so no caller changes.
 *
 * This module has no runtime imports so the adapter can be unit-tested
 * outside the browser with a recording fake bridge (TASK-18 fake
 * spec). Type-only imports are erased at runtime.
 */

import type { LogicGraphAsset } from "../hooks/useLogicGraph";
import type { LogicGraphCatalogEntry } from "./logic-graphs";

/** Bridge seam: the `callBridge` subset this flow needs. */
export type LogicBridgeCall = (
  name: string,
  ...args: unknown[]
) => Promise<unknown>;

export interface LogicApiDeps {
  call: LogicBridgeCall;
  /** Resolves when the WASM engine is ready (mirrors `bridgeReady`). */
  ready: () => Promise<void>;
}

/**
 * Typed failure for a missing Logic Graph (TASK-15 `SceneRenameError`
 * style): branch on `error.code === "NOT_FOUND"` / `error.assetId`
 * instead of matching the Rust string.
 */
export class LogicGraphNotFoundError extends Error {
  readonly code = "NOT_FOUND";
  readonly assetId: string;

  constructor(assetId: string, message: string) {
    super(message);
    this.name = "LogicGraphNotFoundError";
    this.assetId = assetId;
  }
}

/**
 * Typed failure for malformed JSON returned across the bridge.
 * Never a raw `SyntaxError`.
 */
export class LogicGraphInvalidJsonError extends Error {
  readonly code = "INVALID_JSON";

  constructor(message: string) {
    super(message);
    this.name = "LogicGraphInvalidJsonError";
  }
}

const LOGIC_GRAPH_NOT_FOUND_PREFIX = "Logic graph not found: ";
const NO_LOGIC_GRAPH_OPEN_MESSAGE = "No logic graph open";

/**
 * Map a raw bridge throw onto the typed taxonomy above. Unclassified
 * throws (unprefixed serde/OPFS strings, missing-binding `Error`)
 * return unchanged.
 */
function classifyLogicError(error: unknown, assetId?: string): unknown {
  if (typeof error !== "string") return error;
  if (error.startsWith(LOGIC_GRAPH_NOT_FOUND_PREFIX)) {
    const id = assetId ?? error.slice(LOGIC_GRAPH_NOT_FOUND_PREFIX.length);
    return new LogicGraphNotFoundError(id, error);
  }
  return error;
}

/** Parse a bridge payload, mapping `SyntaxError` → typed failure. */
function parseLogicJson<T>(raw: unknown, context: string): T {
  if (typeof raw !== "string") return raw as T;
  try {
    return JSON.parse(raw) as T;
  } catch (e) {
    const detail = e instanceof Error ? e.message : String(e);
    throw new LogicGraphInvalidJsonError(
      `${context} returned invalid JSON: ${detail}`,
    );
  }
}

export interface LogicApi {
  /** List all logic graph catalog entries (built-in recipes included). */
  list(): Promise<LogicGraphCatalogEntry[]>;
  /**
   * Open a Logic Graph asset into the active slot and return its
   * parsed document. Rejects with `LogicGraphNotFoundError` when the
   * id is absent and `LogicGraphInvalidJsonError` on malformed JSON.
   */
  open(assetId: string): Promise<LogicGraphAsset>;
  /**
   * Return the currently active graph, or `null` when none is open.
   * Malformed JSON rejects with `LogicGraphInvalidJsonError` (it no
   * longer collapses into `null` as in the legacy service).
   */
  getActive(): Promise<LogicGraphAsset | null>;
}

export function createLogicApi(deps: LogicApiDeps): LogicApi {
  return {
    async list() {
      await deps.ready();
      let result: unknown;
      try {
        result = await deps.call("list_logic_graph_assets");
      } catch (e) {
        throw classifyLogicError(e);
      }
      return parseLogicJson<LogicGraphCatalogEntry[]>(
        result,
        "list_logic_graph_assets",
      );
    },

    async open(assetId: string) {
      await deps.ready();
      let result: unknown;
      try {
        result = await deps.call("open_logic_graph_asset", assetId);
      } catch (e) {
        throw classifyLogicError(e, assetId);
      }
      return parseLogicJson<LogicGraphAsset>(
        result,
        `open_logic_graph_asset(${assetId})`,
      );
    },

    async getActive() {
      await deps.ready();
      let result: unknown;
      try {
        result = await deps.call("get_logic_graph");
      } catch (e) {
        if (e === NO_LOGIC_GRAPH_OPEN_MESSAGE) return null;
        throw classifyLogicError(e);
      }
      if (!result) return null;
      return parseLogicJson<LogicGraphAsset>(result, "get_logic_graph");
    },
  };
}
