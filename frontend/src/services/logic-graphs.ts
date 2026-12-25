/**
 * Thin wrappers around window.logic_graph_* WASM bindings.
 * All functions wait for the engine to be ready before invoking.
 *
 * NOTE: Uses "Logic Graph" terminology per spec §Logic Bricks.
 * Mirrors the scene-assets.ts service pattern.
 */

import type { LogicGraphAsset } from "../hooks/useLogicGraph";
import { callBridge, bridgeReady } from "./bridge-call";
import { createLogicApi, type LogicApi } from "./logic-api";

/**
 * Result of a successful bind operation.
 */
export interface BindResult {
  binding_id: string;
}

/**
 * Error returned when binding fails.
 */
export interface BindError {
  code: string;
  message: string;
}

/**
 * Logic graph catalog entry — lightweight metadata for the browser list.
 */
export interface LogicGraphCatalogEntry {
  asset_id: string;
  logical_path: string;
  builtin: boolean;
  created_at: number;
  updated_at: number;
}

async function waitForEngine(): Promise<void> {
  await bridgeReady();
}

// ── Catalog revision events (TASK-44) ──────────────────────────────────────
//
// The Rust `LogicGraphCatalog` carries a monotonic `revision` that moves
// once per applied mutation (register/unregister/seed). The UI used to
// re-list the whole catalog every 2s; now it re-lists only when told to:
//   - `emitLogicGraphCatalogChanged()` after a successful JS-side
//     mutation (useLogicGraph.create) — instant invalidation;
//   - a revision mismatch detected on focus/visibility/init — covers
//     bridge-direct creates, missed events, and reloads.
// `getLogicGraphCatalogRevision()` returning `null` (binding missing,
// e.g. a stale WASM bundle) degrades to unconditional re-list, never to
// a silently stale catalog.

export interface LogicGraphCatalogChangedEvent {
  type: "logic-graph-catalog-changed";
}

type LogicGraphCatalogChangedHandler = (
  event: LogicGraphCatalogChangedEvent,
) => void;

const catalogChangedHandlers = new Set<LogicGraphCatalogChangedHandler>();

/**
 * Subscribe to logic graph catalog change notifications.
 * @returns Unsubscribe function.
 */
export function subscribeLogicGraphCatalogEvents(
  handler: LogicGraphCatalogChangedHandler,
): () => void {
  catalogChangedHandlers.add(handler);
  return () => {
    catalogChangedHandlers.delete(handler);
  };
}

/**
 * Notify subscribers that the logic graph catalog changed. Call only
 * after the mutation has succeeded — subscribers re-list immediately.
 * Subscriber errors are caught and logged, never re-thrown.
 */
export function emitLogicGraphCatalogChanged(): void {
  const event: LogicGraphCatalogChangedEvent = {
    type: "logic-graph-catalog-changed",
  };
  for (const handler of catalogChangedHandlers) {
    try {
      handler(event);
    } catch (err) {
      console.error("[logic-graphs] catalog-changed handler error:", err);
    }
  }
}

/**
 * Read the current Rust catalog revision.
 * @returns The revision, or `null` when the binding is unavailable or
 *   returns an unparsable payload (callers then re-list unconditionally).
 */
export async function getLogicGraphCatalogRevision(): Promise<number | null> {
  try {
    await waitForEngine();
    const raw = await callBridge("get_logic_graph_catalog_revision");
    const parsed = typeof raw === "string" ? Number(raw) : NaN;
    return Number.isInteger(parsed) && parsed >= 0 ? parsed : null;
  } catch {
    return null;
  }
}

/**
 * Default LogicApi backend for the list → open → getActive flow
 * (TASK-18). The legacy exports below delegate to it; bind/unbind/
 * field-override operations keep their direct bridge path.
 */
const logicApi: LogicApi = createLogicApi({
  ready: waitForEngine,
  // Dynamic-name seam (LogicBridgeCall-shaped contract): per-method
  // tuples cannot be carried through `(string, unknown[])`, so the
  // cast is confined to this adapter boundary (TASK-427 residual).
  call: (name, ...args) =>
    (callBridge as (name: string, ...args: unknown[]) => Promise<unknown>)(
      name,
      ...args,
    ),
});

/**
 * List all logic graph assets from the catalog.
 * @returns JSON array of LogicGraphCatalogEntry
 */
export async function listLogicGraphAssets(): Promise<
  LogicGraphCatalogEntry[]
> {
  return logicApi.list();
}

/**
 * Open a Logic Graph asset from OPFS into the active graph slot.
 * @param assetId - The asset's stable ID
 * @returns JSON string of the LogicGraphAsset body
 */
export async function openLogicGraphAsset(assetId: string): Promise<string> {
  // Delegates to LogicApi (TASK-18): parsed behind the typed seam
  // (missing id throws LogicGraphNotFoundError) and re-serialized
  // here to keep the legacy Promise<string> signature.
  const graph = await logicApi.open(assetId);
  return JSON.stringify(graph);
}

/**
 * TASK-156: pending "open this bound graph" intent.
 *
 * `handleOpenBoundLogic` loads the entity's bound asset into the
 * backend active slot and records its id here before switching to
 * logic mode. `LogicGraphEditor` peeks the pending id on mount: when
 * the graph its mount-refresh loads matches, it skips the recipe
 * picker (the user already chose a graph — the bound one); any other
 * load clears the intent and keeps the picker. Peeking (not consuming
 * on read) keeps the intent alive across a StrictMode remount, which
 * would otherwise eat a consume-on-read value before the graph loads.
 */
let pendingBoundLogicAssetId: string | null = null;

export function markPendingBoundLogicOpen(assetId: string): void {
  pendingBoundLogicAssetId = assetId;
}

export function peekPendingBoundLogicOpen(): string | null {
  return pendingBoundLogicAssetId;
}

export function clearPendingBoundLogicOpen(): void {
  pendingBoundLogicAssetId = null;
}

/**
 * Get the currently-active LogicGraphAsset as JSON.
 * @returns JSON string of the active graph
 */
export async function getActiveLogicGraph(): Promise<LogicGraphAsset | null> {
  // TASK-18 behavior change (see logic-api.ts header): `null` only
  // when no graph is open; malformed JSON now throws the typed
  // LogicGraphInvalidJsonError instead of collapsing into `null`.
  return logicApi.getActive();
}

/**
 * Bind a LogicGraphAsset (by recipe/asset ID) to a Scene Instance.
 *
 * @param sceneInstanceId - Stable ID of the Scene Instance
 * @param recipeId        - Asset ID of the LogicGraphAsset recipe
 * @param fieldOverrides  - Optional map of field_path → override value
 * @returns binding_id on success
 * @throws BindError on failure
 */
export async function bindLogicInstance(
  sceneInstanceId: string,
  recipeId: string,
  fieldOverrides: Record<string, unknown> = {},
): Promise<string> {
  await waitForEngine();
  const result = await callBridge(
    "bind_logic_graph_to_instance_wasm",
    sceneInstanceId,
    recipeId,
    fieldOverrides,
  );
  // Result is a binding_id string on success
  if (!result || result.startsWith("Err")) {
    throw new Error(
      result ?? "bind_logic_graph_to_instance_wasm returned empty",
    );
  }
  return result;
}

/**
 * Unbind (remove) a logic binding from a Scene Instance.
 *
 * @param sceneInstanceId - Stable ID of the Scene Instance
 * @param bindingId      - Binding ID to remove
 */
export async function unbindLogicInstance(
  sceneInstanceId: string,
  bindingId: string,
): Promise<void> {
  await waitForEngine();
  const result = await callBridge(
    "unbind_logic_graph_from_instance_wasm",
    sceneInstanceId,
    bindingId,
  );
  if (!result || result.startsWith("Err")) {
    throw new Error(
      result ?? "unbind_logic_graph_from_instance_wasm returned empty",
    );
  }
}

/**
 * Set (or update) a field override on an existing logic binding.
 *
 * @param bindingId - Binding ID to update
 * @param fieldPath - Dot-separated field path within the bound graph
 * @param value     - New override value
 */
export async function setLogicFieldOverride(
  bindingId: string,
  fieldPath: string,
  value: unknown,
): Promise<void> {
  await waitForEngine();
  const result = await callBridge(
    "set_binding_field_override_wasm",
    bindingId,
    fieldPath,
    value,
  );
  if (!result || result.startsWith("Err")) {
    throw new Error(result ?? "set_binding_field_override_wasm returned empty");
  }
}
