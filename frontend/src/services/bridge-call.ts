/**
 * Shared bridge-access helper for service adapters (Wave D1).
 *
 * Services keep their public signatures but route every WASM call through
 * the typed EditorGateway bridge — `window.*` is never touched outside
 * engine-bridge/EditorGateway.
 *
 * TASK-427: arguments and returns are inferred from `WindowWithBridge`
 * instead of caller-asserted generics — `callBridge("load_schema", 123)`
 * and assigning its string result to a `number` are compile errors (see
 * the `@ts-expect-error` proofs in `bridge-call.test.ts`). The wire type
 * is the bridge's own declared shape; per-method decoding (JSON string
 * vs plain text vs JS object) stays with each consumer, as before.
 * Remaining untyped seams are the two dynamic-name adapters
 * (`AssetBridgeCall`/`LogicBridgeCall` in asset-api/logic-api), whose
 * `(name: string, ...args: unknown[])` contract cannot carry per-method
 * tuples — they cast at the adapter boundary only.
 *
 * TASK-710 (R26 b12): the typed export map (`BridgeCallableName`,
 * `BridgeArgs`, `BridgeAwaitedReturn`, `BridgeSyncReturn`) is owned by
 * `EditorGateway.ts` next to `WindowWithBridge` and re-exported here
 * for existing importers. A missing binding now throws the typed
 * `BridgeExportUnavailableError` (`code: export_not_available`,
 * `exportName`) instead of a plain `Error` — same historical message
 * text, but consumers can branch on the discriminant (see
 * `isBridgeExportUnavailableError`) rather than matching strings.
 * `hasBridgeExport` answers presence without calling.
 */
import {
  BridgeExportUnavailableError,
  getBridgeFnTyped,
  getEditorGateway,
  type WindowWithBridge,
} from "./EditorGateway";

export {
  BridgeExportUnavailableError,
  isBridgeExportUnavailableError,
} from "./EditorGateway";
export type {
  BridgeArgs,
  BridgeAwaitedReturn,
  BridgeCallableName,
  BridgeSyncReturn,
} from "./EditorGateway";
// TASK-723: logic-read observation helpers are bridge-owned state
// primitives exported by engine-bridge; expose them through this
// sanctioned services facade so hooks do not import engine-bridge.
export {
  abandonLogicActivation,
  beginLogicActivation,
  getLogicConnectionEpoch,
  getLogicReadHealth,
  getLogicReadObservation,
  getPendingLogicActivation,
  joinLogicRead,
  publishLogicActivation,
  publishLogicRead,
  subscribeLogicReadObservation,
} from "../engine-bridge";
export type {
  LogicReadDataAction,
  LogicReadHealth,
  LogicReadOutcome,
} from "../engine-bridge";
import type {
  BridgeArgs as BridgeArgsT,
  BridgeAwaitedReturn as BridgeAwaitedReturnT,
  BridgeCallableName as BridgeCallableNameT,
  BridgeSyncReturn as BridgeSyncReturnT,
} from "./EditorGateway";

export function bridge(): WindowWithBridge | null {
  return getEditorGateway().bridge;
}

/**
 * TASK-790: typed-lane bridge-call counter. Every `callBridge` /
 * `callBridgeSync` invocation bumps it (including calls that then
 * throw unavailable — the attempt is observable work). This counts
 * ONLY the typed lane above; lanes that read the gateway bridge
 * directly (e.g. `useLogicActivation`) are not counted here and the
 * Diagnóstico origin column says so. Deltas between two snapshots
 * attribute calls to a window (e.g. one studio open).
 */
let typedBridgeCallCount = 0;

export function getTypedBridgeCallCount(): number {
  return typedBridgeCallCount;
}

export async function bridgeReady(): Promise<void> {
  await getEditorGateway().whenReady();
}

/**
 * Presence check without calling: true only when the live registry
 * holds a callable under `name`. An absent WASM export is never
 * registered as present (TASK-459/697 conditional registration,
 * generalized by TASK-710's `registerBridgeBinding` in
 * engine-bridge), so this distinguishes indisponibilidad from a
 * binding that exists and may fail at call time.
 */
export function hasBridgeExport<K extends BridgeCallableNameT>(
  name: K,
): boolean {
  return getBridgeFnTyped(name) !== undefined;
}

/**
 * Call a bridge binding by name with the given args. Throws
 * `BridgeExportUnavailableError` when the binding is missing
 * (fail-fast contract, same message as the old window.* access, now
 * with the `export_not_available` code discriminant).
 */
export async function callBridge<K extends BridgeCallableNameT>(
  name: K,
  ...args: BridgeArgsT<K>
): Promise<BridgeAwaitedReturnT<K>> {
  typedBridgeCallCount += 1;
  const fn = getBridgeFnTyped(name);
  if (fn === undefined) {
    throw new BridgeExportUnavailableError(String(name));
  }
  const result = await (fn as (...a: unknown[]) => unknown)(...args);
  return result as BridgeAwaitedReturnT<K>;
}

/**
 * Synchronous bridge call for components that read values without await
 * (e.g. useMemo/useEffect bodies). Mirrors the legacy `window.*` sync
 * access; throws `BridgeExportUnavailableError` if the binding is
 * missing.
 */
export function callBridgeSync<K extends BridgeCallableNameT>(
  name: K,
  ...args: BridgeArgsT<K>
): BridgeSyncReturnT<K> {
  typedBridgeCallCount += 1;
  const fn = getBridgeFnTyped(name);
  if (fn === undefined) {
    throw new BridgeExportUnavailableError(String(name));
  }
  return (fn as (...a: unknown[]) => unknown)(...args) as BridgeSyncReturnT<K>;
}
