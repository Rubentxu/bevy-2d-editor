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
 */
import { getEditorGateway, type WindowWithBridge } from "./EditorGateway";

export function bridge(): WindowWithBridge | null {
  return getEditorGateway().bridge;
}

export async function bridgeReady(): Promise<void> {
  await getEditorGateway().whenReady();
}

/** Bridge keys that hold callables (excludes the `__bevyEngineStarted` flag). */
export type BridgeCallableName = Extract<
  {
    [K in keyof WindowWithBridge]: NonNullable<WindowWithBridge[K]> extends (
      ...a: never[]
    ) => unknown
      ? K
      : never;
  }[keyof WindowWithBridge],
  keyof WindowWithBridge
>;

type BridgeFn<K extends BridgeCallableName> = NonNullable<WindowWithBridge[K]>;

/** Argument tuple inferred from the bridge binding's own signature. */
export type BridgeArgs<K extends BridgeCallableName> =
  BridgeFn<K> extends (...args: infer A) => unknown ? A : never;

/** Awaited return inferred from the bridge binding's own signature. */
export type BridgeAwaitedReturn<K extends BridgeCallableName> =
  BridgeFn<K> extends (...args: never[]) => infer R ? Awaited<R> : never;

/**
 * Synchronous return: the non-Promise arm of the binding's return union.
 * A binding typed as only returning a Promise yields `never` here, so
 * reading it synchronously is a compile error instead of a Promise
 * object silently treated as a value.
 */
export type BridgeSyncReturn<K extends BridgeCallableName> =
  BridgeFn<K> extends (...args: never[]) => infer R
    ? Exclude<R, Promise<unknown>>
    : never;

/**
 * Call a bridge binding by name with the given args. Throws if the binding
 * is missing (fail-fast contract, same as the old window.* access).
 */
export async function callBridge<K extends BridgeCallableName>(
  name: K,
  ...args: BridgeArgs<K>
): Promise<BridgeAwaitedReturn<K>> {
  const b = bridge();
  const fn = b?.[name];
  if (typeof fn !== "function") {
    throw new Error(`${String(name)} export not available`);
  }
  const result = await (fn as (...a: unknown[]) => unknown)(...args);
  return result as BridgeAwaitedReturn<K>;
}

/**
 * Synchronous bridge call for components that read values without await
 * (e.g. useMemo/useEffect bodies). Mirrors the legacy `window.*` sync
 * access; throws if the binding is missing.
 */
export function callBridgeSync<K extends BridgeCallableName>(
  name: K,
  ...args: BridgeArgs<K>
): BridgeSyncReturn<K> {
  const b = bridge();
  const fn = b?.[name];
  if (typeof fn !== "function") {
    throw new Error(`${String(name)} export not available`);
  }
  return (fn as (...a: unknown[]) => unknown)(...args) as BridgeSyncReturn<K>;
}
