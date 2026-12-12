/**
 * Recording fakes for LogicApi (TASK-18), mirroring the TASK-17
 * `scene-api-fake.ts` idiom as a sibling helper (that helper is
 * SceneApi-specific; nothing here is shared with it).
 *
 * Two layers:
 * - `FakeLogicApi` implements the real `LogicApi` contract over an
 *   in-memory catalog/graph store, records every intent call, and
 *   throws the real typed errors for missing graphs.
 * - `createRecordingBridgeCall` fakes the `LogicBridgeCall` seam so
 *   tests can exercise the REAL `createLogicApi` adapter — including
 *   its Rust-string classification and JSON guard — by scripting raw
 *   bridge returns/throws per binding name. Feeding malformed JSON
 *   through this seam must surface `LogicGraphInvalidJsonError`,
 *   never a raw `SyntaxError` (falsation: removing the adapter's
 *   parse guard flips these assertions red).
 *
 * Contract binding: `FakeLogicApi implements LogicApi` plus the
 * `Expect<Equal<…>>` tuple locks at the bottom pin the exact method
 * signatures. The CI `npx tsc --noEmit` gate only covers `src`; the
 * binding gate is the explicit-files tsc run documented in the
 * TASK-18 fake spec header.
 */

import type { LogicGraphAsset } from "../../src/hooks/useLogicGraph";
import {
  createLogicApi,
  LogicGraphInvalidJsonError,
  LogicGraphNotFoundError,
  type LogicApi,
  type LogicBridgeCall,
} from "../../src/services/logic-api";
import type { LogicGraphCatalogEntry } from "../../src/services/logic-graphs";

export { LogicGraphInvalidJsonError, LogicGraphNotFoundError };

/** One recorded intent call on `FakeLogicApi`. */
export interface RecordedLogicCall {
  method: "list" | "open" | "getActive";
  args: unknown[];
  state: "pending" | "settled";
  result?: unknown;
  error?: unknown;
}

export interface FakeLogicApiOptions {
  entries?: LogicGraphCatalogEntry[];
  graphs?: Record<string, LogicGraphAsset>;
  activeAssetId?: string;
}

function clone<T>(value: T): T {
  return JSON.parse(JSON.stringify(value)) as T;
}

/**
 * In-memory `LogicApi` fake. Successful `open` selects the active
 * graph (deep-cloned, like the real OPFS roundtrip); `getActive`
 * returns the active graph or `null` when none is open. Missing ids
 * reject with the real `LogicGraphNotFoundError`.
 */
export class FakeLogicApi implements LogicApi {
  readonly calls: RecordedLogicCall[] = [];
  private readonly entries: LogicGraphCatalogEntry[];
  private readonly graphs = new Map<string, LogicGraphAsset>();
  private active: LogicGraphAsset | null = null;

  constructor(options: FakeLogicApiOptions = {}) {
    this.entries = clone(options.entries ?? []);
    for (const [id, graph] of Object.entries(options.graphs ?? {})) {
      this.graphs.set(id, clone(graph));
    }
    if (options.activeAssetId !== undefined) {
      this.active = clone(this.graphs.get(options.activeAssetId) ?? null);
    }
  }

  seedEntry(entry: LogicGraphCatalogEntry): void {
    this.entries.push(clone(entry));
  }

  seedGraph(graph: LogicGraphAsset): void {
    this.graphs.set(graph.asset_id, clone(graph));
  }

  get activeAssetId(): string | null {
    return this.active?.asset_id ?? null;
  }

  /** The fake viewed exactly as the real `LogicApi` contract. */
  asLogicApi(): LogicApi {
    return this;
  }

  private record(
    method: RecordedLogicCall["method"],
    args: unknown[],
  ): RecordedLogicCall {
    const call: RecordedLogicCall = { method, args, state: "pending" };
    this.calls.push(call);
    return call;
  }

  async list(): Promise<LogicGraphCatalogEntry[]> {
    const call = this.record("list", []);
    const result = clone(this.entries);
    call.state = "settled";
    call.result = result;
    return result;
  }

  async open(assetId: string): Promise<LogicGraphAsset> {
    const call = this.record("open", [assetId]);
    try {
      const stored = this.graphs.get(assetId);
      const entry = this.entries.find((e) => e.asset_id === assetId);
      if (!stored || !entry) {
        throw new LogicGraphNotFoundError(
          assetId,
          `Logic graph not found: ${assetId}`,
        );
      }
      this.active = clone(stored);
      const result = clone(this.active);
      call.state = "settled";
      call.result = result;
      return result;
    } catch (error) {
      call.state = "settled";
      call.error = error;
      throw error;
    }
  }

  async getActive(): Promise<LogicGraphAsset | null> {
    const call = this.record("getActive", []);
    const result = this.active ? clone(this.active) : null;
    call.state = "settled";
    call.result = result;
    return result;
  }
}

export function createFakeLogicApi(
  options: FakeLogicApiOptions = {},
): FakeLogicApi {
  return new FakeLogicApi(options);
}

// Contract lock: exact tuple equality between fake and real
// `LogicApi` methods. Signature drift fails type-checking here.
type Expect<T extends true> = T;
type Equal<X, Y> =
  (<T>() => T extends X ? 1 : 2) extends <T>() => T extends Y ? 1 : 2
    ? true
    : false;
export type FakeLogicApiListParamsMatch = Expect<
  Equal<Parameters<FakeLogicApi["list"]>, Parameters<LogicApi["list"]>>
>;
export type FakeLogicApiListReturnMatch = Expect<
  Equal<ReturnType<FakeLogicApi["list"]>, ReturnType<LogicApi["list"]>>
>;
export type FakeLogicApiOpenParamsMatch = Expect<
  Equal<Parameters<FakeLogicApi["open"]>, Parameters<LogicApi["open"]>>
>;
export type FakeLogicApiOpenReturnMatch = Expect<
  Equal<ReturnType<FakeLogicApi["open"]>, ReturnType<LogicApi["open"]>>
>;
export type FakeLogicApiGetActiveParamsMatch = Expect<
  Equal<
    Parameters<FakeLogicApi["getActive"]>,
    Parameters<LogicApi["getActive"]>
  >
>;
export type FakeLogicApiGetActiveReturnMatch = Expect<
  Equal<
    ReturnType<FakeLogicApi["getActive"]>,
    ReturnType<LogicApi["getActive"]>
  >
>;

/** One recorded dispatch through `createRecordingBridgeCall`. */
export interface RecordedBridgeCallRecord {
  name: string;
  args: unknown[];
  state: "pending" | "settled";
  result?: unknown;
  error?: unknown;
}

/** Test-controlled deferred bridge outcome. */
export interface DeferredBridgeOutcome {
  readonly promise: Promise<unknown>;
  readonly settled: boolean;
  resolve(value: unknown): void;
  reject(error: unknown): void;
}

class DeferredBridgeOutcomeImpl implements DeferredBridgeOutcome {
  settled = false;
  readonly promise: Promise<unknown>;
  private resolveFn: (value: unknown) => void = () => undefined;
  private rejectFn: (error: unknown) => void = () => undefined;

  constructor() {
    this.promise = new Promise<unknown>((resolve, reject) => {
      this.resolveFn = (value) => {
        this.settled = true;
        resolve(value);
      };
      this.rejectFn = (error) => {
        this.settled = true;
        reject(error);
      };
    });
  }

  resolve(value: unknown): void {
    if (!this.settled) this.resolveFn(value);
  }

  reject(error: unknown): void {
    if (!this.settled) this.rejectFn(error);
  }
}

type QueuedBridgeOutcome =
  | { kind: "value"; value: unknown }
  | { kind: "throw"; error: unknown }
  | { kind: "deferred"; deferred: DeferredBridgeOutcomeImpl };

export interface RecordingBridgeCall {
  /** Real `LogicBridgeCall` seam — wire into `createLogicApi`. */
  call: LogicBridgeCall;
  calls: RecordedBridgeCallRecord[];
  queueValue(binding: string, value: unknown): void;
  queueThrow(binding: string, error: unknown): void;
  queueDeferred(binding: string): DeferredBridgeOutcome;
}

/**
 * Bridge-seam fake for exercising the REAL `createLogicApi` adapter
 * (Rust-string classification + JSON guard included) without a
 * browser. Outcomes are scripted FIFO per binding name; unscripted
 * calls resolve with `undefined`. `ready` resolves immediately.
 */
export function createRecordingBridgeCall(): RecordingBridgeCall {
  const calls: RecordedBridgeCallRecord[] = [];
  const queues = new Map<string, QueuedBridgeOutcome[]>();

  const enqueue = (binding: string, outcome: QueuedBridgeOutcome): void => {
    const queue = queues.get(binding) ?? [];
    queue.push(outcome);
    queues.set(binding, queue);
  };

  const call: LogicBridgeCall = async (name, ...args) => {
    const record: RecordedBridgeCallRecord = {
      name,
      args,
      state: "pending",
    };
    calls.push(record);
    const outcome = queues.get(name)?.shift();
    try {
      let result: unknown;
      if (outcome === undefined) {
        result = undefined;
      } else if (outcome.kind === "value") {
        result = outcome.value;
      } else if (outcome.kind === "throw") {
        throw outcome.error;
      } else {
        result = await outcome.deferred.promise;
      }
      record.state = "settled";
      record.result = result;
      return result;
    } catch (error) {
      record.state = "settled";
      record.error = error;
      throw error;
    }
  };

  return {
    call,
    calls,
    queueValue: (binding, value) => enqueue(binding, { kind: "value", value }),
    queueThrow: (binding, error) => enqueue(binding, { kind: "throw", error }),
    queueDeferred: (binding) => {
      const deferred = new DeferredBridgeOutcomeImpl();
      enqueue(binding, { kind: "deferred", deferred });
      return deferred;
    },
  };
}

/** Wire the REAL adapter to a recording bridge (ready = immediate). */
export function createLogicApiWithRecordingBridge(
  bridge: RecordingBridgeCall,
): LogicApi {
  return createLogicApi({ call: bridge.call, ready: async () => undefined });
}
