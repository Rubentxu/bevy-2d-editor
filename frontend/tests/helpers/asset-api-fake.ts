/**
 * Recording fakes for AssetApi (TASK-18), mirroring the TASK-17
 * `scene-api-fake.ts` idiom as a sibling helper (that helper is
 * SceneApi-specific; nothing here is shared with it).
 *
 * Two layers:
 * - `FakeAssetApi` implements the real `AssetApi` contract over an
 *   in-memory catalog/document store, records every intent call, and
 *   throws the real typed errors for missing/not-open assets.
 * - `createRecordingBridgeCall` fakes the `AssetBridgeCall` seam so
 *   tests can exercise the REAL `createAssetApi` adapter — including
 *   its Rust-string classification and JSON guard — by scripting raw
 *   bridge returns/throws per binding name. Feeding malformed JSON
 *   through this seam must surface `AssetInvalidJsonError`, never a
 *   raw `SyntaxError` (falsation: removing the adapter's parse guard
 *   flips these assertions red).
 *
 * Contract binding: `FakeAssetApi implements AssetApi` plus the
 * `Expect<Equal<…>>` tuple locks at the bottom pin the exact method
 * signatures. The CI `npx tsc --noEmit` gate only covers `src`; the
 * binding gate is the explicit-files tsc run documented in the
 * TASK-18 fake spec header.
 */

import {
  AssetInvalidJsonError,
  AssetNotFoundError,
  AssetNotOpenError,
  createAssetApi,
  type AssetApi,
  type AssetBridgeCall,
} from "../../src/services/asset-api";
import type {
  SceneAssetCatalogEntry,
  SceneAssetDocument,
} from "../../src/services/scene-assets";

export { AssetInvalidJsonError, AssetNotFoundError, AssetNotOpenError };

/** One recorded intent call on `FakeAssetApi`. */
export interface RecordedAssetCall {
  method: "list" | "open" | "save";
  args: unknown[];
  state: "pending" | "settled";
  result?: unknown;
  error?: unknown;
}

export interface FakeAssetApiOptions {
  entries?: SceneAssetCatalogEntry[];
  documents?: Record<string, SceneAssetDocument>;
}

function clone<T>(value: T): T {
  return JSON.parse(JSON.stringify(value)) as T;
}

/**
 * In-memory `AssetApi` fake. Successful `open` selects the active
 * document (deep-cloned, like the real OPFS roundtrip); `save` bumps
 * its version and records the call. Missing ids reject with the real
 * `AssetNotFoundError`; `save` with nothing open rejects with
 * `AssetNotOpenError`.
 */
export class FakeAssetApi implements AssetApi {
  readonly calls: RecordedAssetCall[] = [];
  private readonly entries: SceneAssetCatalogEntry[];
  private readonly documents = new Map<string, SceneAssetDocument>();
  private active: SceneAssetDocument | null = null;

  constructor(options: FakeAssetApiOptions = {}) {
    this.entries = clone(options.entries ?? []);
    for (const [id, doc] of Object.entries(options.documents ?? {})) {
      this.documents.set(id, clone(doc));
    }
  }

  seedEntry(entry: SceneAssetCatalogEntry): void {
    this.entries.push(clone(entry));
  }

  seedDocument(doc: SceneAssetDocument): void {
    this.documents.set(doc.asset_id, clone(doc));
  }

  get activeAssetId(): string | null {
    return this.active?.asset_id ?? null;
  }

  /** The fake viewed exactly as the real `AssetApi` contract. */
  asAssetApi(): AssetApi {
    return this;
  }

  private record(
    method: RecordedAssetCall["method"],
    args: unknown[],
  ): RecordedAssetCall {
    const call: RecordedAssetCall = { method, args, state: "pending" };
    this.calls.push(call);
    return call;
  }

  async list(roleFilter?: string): Promise<SceneAssetCatalogEntry[]> {
    const call = this.record("list", [roleFilter]);
    try {
      const filtered =
        roleFilter === undefined
          ? this.entries
          : this.entries.filter((e) => e.role === roleFilter);
      const result = clone(filtered);
      call.state = "settled";
      call.result = result;
      return result;
    } catch (error) {
      call.state = "settled";
      call.error = error;
      throw error;
    }
  }

  async open(assetId: string): Promise<SceneAssetDocument> {
    const call = this.record("open", [assetId]);
    try {
      const stored = this.documents.get(assetId);
      const entry = this.entries.find((e) => e.asset_id === assetId);
      if (!stored || !entry) {
        throw new AssetNotFoundError(assetId, `Asset not found: ${assetId}`);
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

  async save(): Promise<string> {
    const call = this.record("save", []);
    try {
      if (!this.active) {
        throw new AssetNotOpenError("No asset open");
      }
      this.active.version += 1;
      this.documents.set(this.active.asset_id, clone(this.active));
      const entry = this.entries.find(
        (e) => e.asset_id === this.active?.asset_id,
      );
      if (entry) entry.current_version = this.active.version;
      const result = `Saved ${this.active.logical_path} v${this.active.version}`;
      call.state = "settled";
      call.result = result;
      return result;
    } catch (error) {
      call.state = "settled";
      call.error = error;
      throw error;
    }
  }
}

export function createFakeAssetApi(
  options: FakeAssetApiOptions = {},
): FakeAssetApi {
  return new FakeAssetApi(options);
}

// Contract lock (AC2-style): exact tuple equality between fake and
// real `AssetApi` methods. Signature drift fails type-checking here.
type Expect<T extends true> = T;
type Equal<X, Y> =
  (<T>() => T extends X ? 1 : 2) extends <T>() => T extends Y ? 1 : 2
    ? true
    : false;
export type FakeAssetApiListParamsMatch = Expect<
  Equal<Parameters<FakeAssetApi["list"]>, Parameters<AssetApi["list"]>>
>;
export type FakeAssetApiListReturnMatch = Expect<
  Equal<ReturnType<FakeAssetApi["list"]>, ReturnType<AssetApi["list"]>>
>;
export type FakeAssetApiOpenParamsMatch = Expect<
  Equal<Parameters<FakeAssetApi["open"]>, Parameters<AssetApi["open"]>>
>;
export type FakeAssetApiOpenReturnMatch = Expect<
  Equal<ReturnType<FakeAssetApi["open"]>, ReturnType<AssetApi["open"]>>
>;
export type FakeAssetApiSaveParamsMatch = Expect<
  Equal<Parameters<FakeAssetApi["save"]>, Parameters<AssetApi["save"]>>
>;
export type FakeAssetApiSaveReturnMatch = Expect<
  Equal<ReturnType<FakeAssetApi["save"]>, ReturnType<AssetApi["save"]>>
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
  /** Real `AssetBridgeCall` seam — wire into `createAssetApi`. */
  call: AssetBridgeCall;
  calls: RecordedBridgeCallRecord[];
  queueValue(binding: string, value: unknown): void;
  queueThrow(binding: string, error: unknown): void;
  queueDeferred(binding: string): DeferredBridgeOutcome;
}

/**
 * Bridge-seam fake for exercising the REAL `createAssetApi` adapter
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

  const call: AssetBridgeCall = async (name, ...args) => {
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
export function createAssetApiWithRecordingBridge(
  bridge: RecordingBridgeCall,
): AssetApi {
  return createAssetApi({ call: bridge.call, ready: async () => undefined });
}
