/**
 * Recording fake SceneApi for browser-free component tests (TASK-17).
 *
 * Contract binding (AC2): `FakeSceneApi` declares `implements SceneApi`,
 * `createRecordingDispatch` returns the real `SceneDispatch` seam type,
 * and the `FakeSceneApiReparent*Match` assertions below pin the exact
 * parameter and return tuples of `SceneApi.reparent` (plain
 * `implements` would tolerate added/removed parameters under method
 * bivariance). Type-checking this file against
 * `src/services/scene-api.ts` therefore fails when the real contract
 * drifts. The CI `npx tsc --noEmit` gate only covers `src` (tsconfig
 * `include: ["src"]`); the binding gate is the explicit-files tsc run
 * documented in the TASK-17 spec header.
 *
 * Scope boundaries, characterized from the real handler:
 * - Reparent: `useSceneHandlers.handleReparent` builds the api via
 *   `createSceneApi({ dispatch: scene.dispatch, getCurrentParent })`,
 *   awaits `reparent`, and branches on `result.error` to toast. The
 *   fake records the intent and the envelope built by the REAL
 *   `buildReparentEnvelope`, scripts the `DispatchResult`, and exposes
 *   the pending state at that same async dispatch seam. There is no
 *   loading flag in the current handler, so no UI loading state is
 *   invented or asserted here.
 * - Error: scripted outcomes resolve with `DispatchResult.error`
 *   (cycle / unknown-id style), exactly like the gateway-normalized
 *   real path; the fake never throws for a scripted outcome and never
 *   swallows the error. Rejection is only possible when a test
 *   explicitly rejects a queued deferred.
 * - Undo: the real `SceneApi` interface has NO undo method. Real undo
 *   lives in `handleUndo` (`(window as any).__editorTest__.undo()` from the WASM op
 *   log, then `scene.refresh()`). `FakeSceneApi.undo()` models only the
 *   dispatch-level inverse replay (inverse envelope + parent restore);
 *   WASM op-log inversion, snapshot refresh, and selection clearing
 *   remain covered solely by the real-bridge Playwright specs.
 */

import type { DispatchResult } from "../../src/services/EditorGateway";
import {
  buildReparentEnvelope,
  type ReparentEnvelope,
  type SceneApi,
  type SceneDispatch,
} from "../../src/services/scene-api";

/** One recorded `reparent` intent plus its wire envelope and outcome. */
export interface RecordedReparentCall {
  entityId: string;
  newParentId: string | null;
  /** Parent captured before dispatch (mirrors `getCurrentParent`). */
  oldParentId: string | null;
  envelope: ReparentEnvelope;
  state: "pending" | "settled";
  /** Set once settled without rejection; stays undefined on reject. */
  result?: DispatchResult;
}

/** One recorded fake-undo (inverse replay) — not part of `SceneApi`. */
export interface RecordedUndoCall {
  entityId: string;
  restoredParentId: string | null;
  inverseEnvelope: ReparentEnvelope;
  result: DispatchResult;
}

/** Test-controlled deferred outcome for pending/loading proofs. */
export interface DeferredOutcome {
  readonly promise: Promise<DispatchResult>;
  readonly settled: boolean;
  resolve(result: DispatchResult): void;
  reject(error: unknown): void;
}

class DeferredOutcomeImpl implements DeferredOutcome {
  settled = false;
  readonly promise: Promise<DispatchResult>;
  private resolveFn: (result: DispatchResult) => void = () => undefined;
  private rejectFn: (error: unknown) => void = () => undefined;

  constructor() {
    this.promise = new Promise<DispatchResult>((resolve, reject) => {
      this.resolveFn = (result) => {
        this.settled = true;
        resolve(result);
      };
      this.rejectFn = (error) => {
        this.settled = true;
        reject(error);
      };
    });
  }

  resolve(result: DispatchResult): void {
    if (!this.settled) this.resolveFn(result);
  }

  reject(error: unknown): void {
    if (!this.settled) this.rejectFn(error);
  }
}

type QueuedOutcome =
  | { kind: "result"; result: DispatchResult }
  | { kind: "deferred"; deferred: DeferredOutcomeImpl };

class OutcomeQueue {
  private readonly items: QueuedOutcome[] = [];

  queueResult(result: DispatchResult): void {
    this.items.push({ kind: "result", result });
  }

  queueDeferred(): DeferredOutcome {
    const deferred = new DeferredOutcomeImpl();
    this.items.push({ kind: "deferred", deferred });
    return deferred;
  }

  take(): QueuedOutcome | undefined {
    return this.items.shift();
  }

  async settle(outcome: QueuedOutcome): Promise<DispatchResult> {
    if (outcome.kind === "deferred") return outcome.deferred.promise;
    return outcome.result;
  }
}

export interface FakeSceneApiOptions {
  /** Initial parent per entity id (`null`/absent = scene root). */
  parents?: Record<string, string | null>;
  /** Envelope timestamp source; pin in tests for exact equality. */
  now?: () => number;
}

interface UndoEntry {
  entityId: string;
  previousParentId: string | null;
}

/**
 * Recording `SceneApi` fake. Implements the real contract, records
 * every call (intent + envelope + outcome), scripts outcomes FIFO,
 * and models dispatch-level undo via the inverse envelope. Successful
 * reparents update the parent map and push an undo entry; error
 * outcomes leave the tree and the undo stack untouched.
 */
export class FakeSceneApi implements SceneApi {
  readonly calls: RecordedReparentCall[] = [];
  readonly undoCalls: RecordedUndoCall[] = [];
  private readonly parents = new Map<string, string | null>();
  private readonly undoStack: UndoEntry[] = [];
  private readonly outcomes = new OutcomeQueue();
  private readonly now: () => number;

  constructor(options: FakeSceneApiOptions = {}) {
    for (const [id, parent] of Object.entries(options.parents ?? {})) {
      this.parents.set(id, parent);
    }
    this.now = options.now ?? (() => Date.now());
  }

  /** Current parent, or `null` at the root / for unknown ids. */
  getParent(entityId: string): string | null {
    return this.parents.get(entityId) ?? null;
  }

  /** `SceneApiDeps.getCurrentParent`-shaped accessor for wiring. */
  getCurrentParent = (entityId: string): string | null =>
    this.getParent(entityId);

  seedParent(entityId: string, parentId: string | null): void {
    this.parents.set(entityId, parentId);
  }

  get canUndo(): boolean {
    return this.undoStack.length > 0;
  }

  get undoDepth(): number {
    return this.undoStack.length;
  }

  /** Script the next call to resolve with `result` verbatim. */
  queueResult(result: DispatchResult): this {
    this.outcomes.queueResult(result);
    return this;
  }

  /** Script the next call to resolve with `{ error }` (no throw). */
  queueError(error: string): this {
    return this.queueResult({ error });
  }

  /** Script the next call to resolve with a success snapshot. */
  queueSuccess(snapshot: unknown): this {
    return this.queueResult({ snapshot });
  }

  /** Script the next call to pend until the test settles it. */
  queueDeferred(): DeferredOutcome {
    return this.outcomes.queueDeferred();
  }

  /** The fake viewed exactly as the real `SceneApi` contract. */
  asSceneApi(): SceneApi {
    return this;
  }

  async reparent(
    entityId: string,
    newParentId: string | null,
  ): Promise<DispatchResult> {
    const oldParentId = this.getParent(entityId);
    const call: RecordedReparentCall = {
      entityId,
      newParentId,
      oldParentId,
      envelope: buildReparentEnvelope(
        entityId,
        oldParentId,
        newParentId,
        this.now(),
      ),
      state: "pending",
    };
    this.calls.push(call);
    const outcome = this.outcomes.take();
    try {
      const scripted =
        outcome === undefined ? undefined : await this.outcomes.settle(outcome);
      let result: DispatchResult;
      if (scripted === undefined) {
        this.parents.set(entityId, newParentId);
        result = { snapshot: this.defaultSnapshot() };
      } else {
        result = scripted;
        if (result.error === undefined) {
          this.parents.set(entityId, newParentId);
        }
      }
      call.state = "settled";
      call.result = result;
      if (result.error === undefined) {
        this.undoStack.push({ entityId, previousParentId: oldParentId });
      }
      return result;
    } catch (error) {
      call.state = "settled";
      throw error;
    }
  }

  /**
   * Dispatch-level undo model: replays the inverse envelope recorded
   * for the last successful reparent and restores the prior parent.
   * NOT part of the `SceneApi` contract — see the module header for
   * what the real `window.__editorTest__.undo()` path adds beyond this.
   */
  async undo(): Promise<DispatchResult> {
    const entry = this.undoStack.pop();
    if (entry === undefined) {
      return { error: "FakeSceneApi: nothing to undo" };
    }
    const inverseEnvelope = buildReparentEnvelope(
      entry.entityId,
      this.getParent(entry.entityId),
      entry.previousParentId,
      this.now(),
    );
    this.parents.set(entry.entityId, entry.previousParentId);
    const result: DispatchResult = { snapshot: this.defaultSnapshot() };
    this.undoCalls.push({
      entityId: entry.entityId,
      restoredParentId: entry.previousParentId,
      inverseEnvelope,
      result,
    });
    return result;
  }

  private defaultSnapshot(): unknown {
    return {
      entities: Array.from(this.parents, ([id, parent]) => ({
        id,
        parent: parent ?? undefined,
      })),
    };
  }
}

export function createFakeSceneApi(
  options: FakeSceneApiOptions = {},
): FakeSceneApi {
  return new FakeSceneApi(options);
}

// Contract lock (AC2): exact tuple equality between the fake's
// `reparent` and the real `SceneApi["reparent"]`. Any drift in
// parameter count/types or return type makes these `Expect<false>`
// declarations fail type-checking of this file.
type Expect<T extends true> = T;
type Equal<X, Y> =
  (<T>() => T extends X ? 1 : 2) extends <T>() => T extends Y ? 1 : 2
    ? true
    : false;
export type FakeSceneApiReparentParamsMatch = Expect<
  Equal<Parameters<FakeSceneApi["reparent"]>, Parameters<SceneApi["reparent"]>>
>;
export type FakeSceneApiReparentReturnMatch = Expect<
  Equal<ReturnType<FakeSceneApi["reparent"]>, ReturnType<SceneApi["reparent"]>>
>;

/** One recorded dispatch through `createRecordingDispatch`. */
export interface RecordedDispatchCall {
  envelope: ReparentEnvelope;
  state: "pending" | "settled";
  result?: DispatchResult;
}

export interface RecordingDispatch {
  /** Real `SceneDispatch` seam — wire into `createSceneApi`. */
  dispatch: SceneDispatch;
  calls: RecordedDispatchCall[];
  envelopes: ReparentEnvelope[];
  queueResult(result: DispatchResult): void;
  queueError(error: string): void;
  queueSuccess(snapshot: unknown): void;
  queueDeferred(): DeferredOutcome;
}

/**
 * Dispatch-seam fake for exercising the REAL `createSceneApi` adapter
 * (envelope building included) without a browser. Records every
 * envelope and scripts `DispatchResult` outcomes FIFO; unscripted
 * calls resolve with `{ snapshot: {} }`.
 */
export function createRecordingDispatch(): RecordingDispatch {
  const calls: RecordedDispatchCall[] = [];
  const outcomes = new OutcomeQueue();
  const dispatch: SceneDispatch = async (envelope: object) => {
    const call: RecordedDispatchCall = {
      envelope: envelope as ReparentEnvelope,
      state: "pending",
    };
    calls.push(call);
    const outcome = outcomes.take();
    try {
      const result =
        outcome === undefined
          ? { snapshot: {} }
          : await outcomes.settle(outcome);
      call.state = "settled";
      call.result = result;
      return result;
    } catch (error) {
      call.state = "settled";
      throw error;
    }
  };
  return {
    dispatch,
    calls,
    get envelopes() {
      return calls.map((c) => c.envelope);
    },
    queueResult: (result) => outcomes.queueResult(result),
    queueError: (error) => outcomes.queueResult({ error }),
    queueSuccess: (snapshot) => outcomes.queueResult({ snapshot }),
    queueDeferred: () => outcomes.queueDeferred(),
  };
}
