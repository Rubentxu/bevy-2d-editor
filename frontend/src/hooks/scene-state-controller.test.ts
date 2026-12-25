/**
 * Headless node proof for single-observation scene publishing
 * (TASK-428, DT-R6-11/12). Compiled and run by the shared TASK-403
 * Node runner (`node tools/pipeline-inventory/node-proofs.mjs`),
 * same harness as `bridge-call.test.ts`.
 *
 * What is real: `createEditorGateway().observeSceneSnapshot` /
 * `.dispatchCommand` over a controlled bridge, and
 * `SceneStateController` — the exact logic `useSceneState` wires
 * to React (no replica). What is simulated: the WASM bridge
 * exports, with a document tagged by its own revision counter so
 * coherence is checkable: a published pair is coherent iff the
 * document tag equals the published revision token.
 *
 * Scenarios (AC #1/#2):
 * - stable bracket: one observation, rev×2 + snap×1 bridge calls
 * - mutation mid-observation (either side of the snapshot read):
 *   discarded, retried, then published coherent — never mismatched
 * - mutation on EVERY attempt: retries exhaust to `unstable`, the
 *   previous coherent pair is kept, nothing is published; a later
 *   revision check converges once the scene settles
 * - out-of-order stale observation arriving after a newer publish:
 *   blocked by the monotonic guard (same scene)
 * - scene switch (counter resets, scene_id changes): accepted
 * - sync-bridge dispatch: snapshot + same-turn revision, the
 *   synchronous SCENE_CHANGED emit is coalesced with no timer and
 *   no duplicate snapshot fetch
 * - async-bridge dispatch with a foreign mutation in flight:
 *   revision stays explicitly unknown (never guessed), publish is
 *   unattributed and the next check refetches a coherent pair
 * - concurrent dispatches serialize (no out-of-order completion)
 * - revision binding unavailable: explicit unknown degrade
 * - snapshot error: typed error surfaced, previous scene kept
 * - unmount mid-fetch / mid-dispatch: nothing publishes afterwards
 */

import {
  __resetEditorGatewayForTests,
  createEditorGateway,
  type EditorGateway,
  type WindowWithBridge,
} from "../services/EditorGateway";
import {
  SceneStateController,
  compareRevisionTokens,
  type SceneDocument,
} from "./scene-state-controller";

// ── tiny assertion helpers (same pattern as bridge-call.test.ts) ───────

let assertions = 0;

function check(condition: boolean, label: string): void {
  assertions += 1;
  if (!condition) {
    throw new Error(`assertion failed: ${label}`);
  }
}

function docTag(document: SceneDocument | null): number {
  if (document === null) return -1;
  const name = document.entities[0]?.name ?? "";
  const match = /^rev-(\d+)$/.exec(name);
  return match === null ? -1 : Number(match[1]);
}

function deferred<T>(): {
  promise: Promise<T>;
  resolve: (value: T) => void;
} {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((r) => {
    resolve = r;
  });
  return { promise, resolve };
}

async function flush(): Promise<void> {
  // Test-harness drain only (production code has no timers — the
  // point of TASK-428); two macrotask turns settle every queued
  // microtask chain in the controller/gateway.
  await new Promise((r) => setTimeout(r, 0));
  await new Promise((r) => setTimeout(r, 0));
}

// ── controlled bridge ──────────────────────────────────────────────────

interface ControlledHooks {
  /** Runs before the snapshot string is built (mutation lands
   * between revBefore and the snapshot content). */
  beforeSnapshot?: (bridge: ControlledBridge) => void;
  /** Runs after the snapshot string is captured (mutation lands
   * between the snapshot content and revAfter). */
  afterSnapshotCapture?: (bridge: ControlledBridge) => void;
  /** Async snapshot lane: return a promise instead of a string. */
  snapshotPromise?: () => Promise<string>;
  /** Async dispatch lane (foreign mutations can interleave). */
  dispatchPromise?: (bridge: ControlledBridge) => Promise<string>;
  throwOnSnapshot?: boolean;
}

class ControlledBridge {
  sceneId = "proof-scene";
  counter = 1;
  calls = { snap: 0, rev: 0, dispatch: 0 };
  hooks: ControlledHooks = {};
  /** Test wiring: sync SCENE_CHANGED emit into the controller. */
  emitSceneChanged: (() => void) | null = null;

  token(): string {
    return `${this.counter}:${this.sceneId}`;
  }

  doc(): SceneDocument {
    return {
      version: "0.1",
      scene_id: this.sceneId,
      name: this.sceneId,
      entities: [{ id: "doc", name: `rev-${this.counter}`, components: [] }],
    };
  }

  mutate(): void {
    this.counter += 1;
  }

  applyDispatch(): string {
    this.mutate();
    const snapshot = this.doc();
    this.emitSceneChanged?.();
    return JSON.stringify({ inverse: null, snapshot });
  }

  asBridge(): WindowWithBridge {
    const bridge: WindowWithBridge = {
      get_scene_revision: () => {
        this.calls.rev += 1;
        return this.token();
      },
      get_scene_snapshot: () => {
        this.calls.snap += 1;
        if (this.hooks.throwOnSnapshot) {
          throw new Error("snapshot boom");
        }
        if (this.hooks.snapshotPromise) return this.hooks.snapshotPromise();
        this.hooks.beforeSnapshot?.(this);
        const captured = JSON.stringify(this.doc());
        this.hooks.afterSnapshotCapture?.(this);
        return captured;
      },
      dispatch_command: () => {
        this.calls.dispatch += 1;
        if (this.hooks.dispatchPromise) {
          return this.hooks.dispatchPromise(this);
        }
        return this.applyDispatch();
      },
    };
    return bridge;
  }
}

// ── recording controller harness ───────────────────────────────────────

interface Harness {
  controller: SceneStateController;
  published: SceneDocument[];
  errors: (string | null)[];
}

function harness(gateway: EditorGateway): Harness {
  const published: SceneDocument[] = [];
  const errors: (string | null)[] = [];
  const controller = new SceneStateController(gateway, {
    onScene: (document) => {
      if (document !== null) published.push(document);
    },
    onError: (message) => errors.push(message),
  });
  return { controller, published, errors };
}

function checkCoherentPair(h: Harness, label: string): void {
  const last = h.published[h.published.length - 1];
  const revision = h.controller.getLastRevision();
  check(last !== undefined, `${label}: something was published`);
  check(revision !== null, `${label}: revision is known`);
  const parsed = revision === null ? null : /^(\d+):/.exec(revision);
  check(
    parsed !== null && Number(parsed[1]) === docTag(last),
    `${label}: published document tag (${docTag(last)}) matches published revision (${revision})`,
  );
}

function checkPublishSequenceMonotonic(h: Harness, label: string): void {
  let previous = -1;
  for (const doc of h.published) {
    const tag = docTag(doc);
    check(
      tag >= previous,
      `${label}: publish sequence never regresses (${previous} -> ${tag})`,
    );
    previous = tag;
  }
}

// ── gateway observation scenarios ──────────────────────────────────────

async function proofObservationBracket(): Promise<void> {
  // Stable: single bracketed observation.
  const stable = new ControlledBridge();
  const gwStable = createEditorGateway(stable.asBridge());
  const obs = await gwStable.observeSceneSnapshot();
  check(obs.status === "ok", "stable: observation ok");
  if (obs.status === "ok") {
    check(obs.revision === "1:proof-scene", "stable: revision token");
    check(
      docTag(obs.snapshot as SceneDocument) === 1,
      "stable: snapshot belongs to the bracketed revision",
    );
  }
  check(
    stable.calls.rev === 2 && stable.calls.snap === 1,
    `stable: rev×2+snap×1 calls (got rev=${stable.calls.rev} snap=${stable.calls.snap})`,
  );

  // Mutation between revBefore and snapshot content: retry coheres.
  const midBefore = new ControlledBridge();
  let mutated = false;
  midBefore.hooks.beforeSnapshot = (b) => {
    if (!mutated) {
      mutated = true;
      b.mutate();
    }
  };
  const gwMidBefore = createEditorGateway(midBefore.asBridge());
  const obsBefore = await gwMidBefore.observeSceneSnapshot();
  check(obsBefore.status === "ok", "mid-before: retry converges");
  if (obsBefore.status === "ok") {
    check(
      obsBefore.revision === "2:proof-scene" &&
        docTag(obsBefore.snapshot as SceneDocument) === 2,
      "mid-before: published pair is the NEWER coherent observation",
    );
  }
  check(
    midBefore.calls.rev === 4 && midBefore.calls.snap === 2,
    `mid-before: two bracket attempts (got rev=${midBefore.calls.rev} snap=${midBefore.calls.snap})`,
  );

  // Mutation between snapshot capture and revAfter: also discarded.
  const midAfter = new ControlledBridge();
  let mutatedAfter = false;
  midAfter.hooks.afterSnapshotCapture = (b) => {
    if (!mutatedAfter) {
      mutatedAfter = true;
      b.mutate();
    }
  };
  const gwMidAfter = createEditorGateway(midAfter.asBridge());
  const obsAfter = await gwMidAfter.observeSceneSnapshot();
  check(obsAfter.status === "ok", "mid-after: retry converges");
  if (obsAfter.status === "ok") {
    check(
      obsAfter.revision === "2:proof-scene" &&
        docTag(obsAfter.snapshot as SceneDocument) === 2,
      "mid-after: stale captured snapshot never attributed to revAfter",
    );
  }

  // Mutation on every attempt: retries exhaust, nothing mismatched.
  const storm = new ControlledBridge();
  storm.hooks.beforeSnapshot = (b) => b.mutate();
  const gwStorm = createEditorGateway(storm.asBridge());
  const obsStorm = await gwStorm.observeSceneSnapshot(3);
  check(obsStorm.status === "unstable", "storm: unstable after retries");
  if (obsStorm.status === "unstable") {
    check(obsStorm.attempts === 3, "storm: exactly the bounded attempts");
  }
  check(
    storm.calls.rev === 6 && storm.calls.snap === 3,
    `storm: 3 brackets × (rev+snap+rev) (got rev=${storm.calls.rev} snap=${storm.calls.snap})`,
  );

  // Scene switch: counter resets but scene_id distinguishes tokens.
  const sceneSwitch = new ControlledBridge();
  const gwSwitch = createEditorGateway(sceneSwitch.asBridge());
  const first = await gwSwitch.observeSceneSnapshot();
  check(
    first.status === "ok" && first.revision === "1:proof-scene",
    "scene-switch: first scene observed",
  );
  sceneSwitch.sceneId = "other-scene";
  sceneSwitch.counter = 1;
  const second = await gwSwitch.observeSceneSnapshot();
  check(second.status === "ok", "scene-switch: second scene observed");
  if (second.status === "ok") {
    check(
      second.revision === "1:other-scene" &&
        (second.snapshot as SceneDocument).scene_id === "other-scene",
      "scene-switch: cross-scene token accepted as its own observation",
    );
  }
  check(
    compareRevisionTokens("1:other-scene", "9:proof-scene") === null,
    "scene-switch: cross-scene tokens are incomparable (no false staleness)",
  );
  check(
    compareRevisionTokens("3:proof-scene", "5:proof-scene") === -2,
    "tokens: same-scene ordering by counter",
  );
}

// ── controller publish scenarios ───────────────────────────────────────

async function proofControllerPublish(): Promise<void> {
  // Exhausted retries through the controller: nothing published,
  // previous pair kept; recovery converges after the storm stops.
  const storm = new ControlledBridge();
  const gwStorm = createEditorGateway(storm.asBridge());
  const hStorm = harness(gwStorm);
  await hStorm.controller.fetchSnapshot();
  checkCoherentPair(hStorm, "storm-recovery: initial publish");
  const publishedBeforeStorm = hStorm.published.length;
  storm.hooks.beforeSnapshot = (b) => b.mutate();
  await hStorm.controller.fetchSnapshot();
  check(
    hStorm.published.length === publishedBeforeStorm,
    "storm: exhausted retries publish nothing (previous pair kept)",
  );
  check(
    hStorm.controller.getLastRevision() === "1:proof-scene",
    "storm: previous revision label untouched by discarded snapshots",
  );
  storm.hooks.beforeSnapshot = undefined;
  await hStorm.controller.checkRevision();
  checkCoherentPair(hStorm, "storm-recovery: checkRevision converges");
  checkPublishSequenceMonotonic(hStorm, "storm-recovery");

  // Snapshot error: typed error, previous scene kept.
  const failing = new ControlledBridge();
  const gwFail = createEditorGateway(failing.asBridge());
  const hFail = harness(gwFail);
  await hFail.controller.fetchSnapshot();
  const beforeError = hFail.published.length;
  failing.hooks.throwOnSnapshot = true;
  await hFail.controller.fetchSnapshot();
  check(
    hFail.published.length === beforeError,
    "error: failed snapshot publishes nothing",
  );
  check(
    hFail.errors.some((e) => e !== null),
    "error: failure surfaced as typed load error",
  );

  // Revision binding unavailable: explicit unknown degrade, and
  // every check refetches (never silently stale).
  const noBinding = new ControlledBridge();
  const bridgeNoBinding = noBinding.asBridge();
  delete bridgeNoBinding.get_scene_revision;
  const gwNoBinding = createEditorGateway(bridgeNoBinding);
  const hNoBinding = harness(gwNoBinding);
  await hNoBinding.controller.fetchSnapshot();
  check(
    hNoBinding.published.length === 1 &&
      hNoBinding.controller.getLastRevision() === null,
    "no-binding: document published with explicitly unknown revision",
  );
  const snapAfterFirst = noBinding.calls.snap;
  await hNoBinding.controller.checkRevision();
  check(
    noBinding.calls.snap > snapAfterFirst,
    "no-binding: revision check refetches unconditionally (degrade preserved)",
  );
}

async function proofOutOfOrderGuard(): Promise<void> {
  // Scripted gateway: a stale observation completing AFTER a newer
  // publish must not regress the pair.
  const staleGate = deferred<ReturnType<typeof makeObservation>>();
  function makeObservation(counter: number) {
    return {
      status: "ok" as const,
      snapshot: {
        version: "0.1",
        scene_id: "proof-scene",
        name: "proof-scene",
        entities: [{ id: "doc", name: `rev-${counter}`, components: [] }],
      } as SceneDocument,
      revision: `${counter}:proof-scene`,
    };
  }
  let observeCalls = 0;
  const stubGateway = {
    observeSceneSnapshot: async () => {
      observeCalls += 1;
      if (observeCalls === 1) return makeObservation(5);
      return staleGate.promise;
    },
    getSceneRevision: async () => "5:proof-scene",
    dispatchCommand: async () => ({}),
  } as unknown as EditorGateway;
  const h = harness(stubGateway);
  await h.controller.fetchSnapshot();
  checkCoherentPair(h, "out-of-order: newer observation published");
  const secondFetch = h.controller.fetchSnapshot();
  await flush();
  staleGate.resolve(makeObservation(3));
  await secondFetch;
  check(
    h.published.length === 1,
    "out-of-order: stale completion published nothing",
  );
  check(
    h.controller.getLastRevision() === "5:proof-scene",
    "out-of-order: newer coherent pair intact",
  );
}

// ── dispatch scenarios ─────────────────────────────────────────────────

async function proofDispatchSync(): Promise<void> {
  const bridge = new ControlledBridge();
  const gw = createEditorGateway(bridge.asBridge());
  const h = harness(gw);
  bridge.emitSceneChanged = () => h.controller.onSceneChangedEvent();
  await h.controller.fetchSnapshot();
  checkCoherentPair(h, "dispatch-sync: initial publish");
  const callsBefore = { ...bridge.calls };

  const result = await h.controller.dispatch({ command: "proof" });
  check(result.error === undefined, "dispatch-sync: no error");
  check(
    result.revision === "2:proof-scene",
    "dispatch-sync: gateway captured the same-turn revision",
  );
  checkCoherentPair(h, "dispatch-sync: snapshot+revision one observation");
  await flush();
  check(
    bridge.calls.snap === callsBefore.snap,
    "dispatch-sync: coalesced scene-changed event caused NO duplicate snapshot fetch (no setTimeout deferral)",
  );
  check(
    bridge.calls.dispatch === callsBefore.dispatch + 1 &&
      bridge.calls.rev === callsBefore.rev + 2,
    `dispatch-sync: dispatch×1 + rev capture×1 + coalesced check×1 (got rev=${bridge.calls.rev - callsBefore.rev})`,
  );

  // Bridge-direct mutation + event: refetch only because token moved.
  bridge.mutate();
  h.controller.onSceneChangedEvent();
  await flush();
  checkCoherentPair(h, "dispatch-sync: event path reconverges");
  check(
    bridge.calls.snap === callsBefore.snap + 1,
    "dispatch-sync: event path fetched exactly one new observation",
  );
}

async function proofDispatchAsyncFallback(): Promise<void> {
  const bridge = new ControlledBridge();
  const gate = deferred<string>();
  bridge.hooks.dispatchPromise = async (b) => {
    const captured = b.applyDispatch();
    // applyDispatch already emitted synchronously; the async lane
    // resolves later, after a foreign mutation lands.
    return gate.promise.then(() => captured);
  };
  const gw = createEditorGateway(bridge.asBridge());
  const h = harness(gw);
  bridge.emitSceneChanged = () => h.controller.onSceneChangedEvent();
  await h.controller.fetchSnapshot();
  checkCoherentPair(h, "dispatch-async: initial publish");

  const pending = h.controller.dispatch({ command: "proof" });
  await flush();
  bridge.mutate(); // foreign mutation while dispatch is in flight
  gate.resolve("");
  const result = await pending;
  check(
    result.revision === null,
    "dispatch-async: revision explicitly unknown (never guessed)",
  );
  check(
    h.controller.getLastRevision() === null,
    "dispatch-async: published pair labelled unknown, not attributed to a foreign revision",
  );
  check(
    docTag(h.published[h.published.length - 1]) === 2,
    "dispatch-async: published document is the real post-dispatch state",
  );
  // Drain first: the dispatch finally-block already started a
  // coalesced checkRevision; an explicit call would join that
  // in-flight fetch instead of publishing synchronously.
  await flush();
  await h.controller.checkRevision();
  await flush();
  checkCoherentPair(
    h,
    "dispatch-async: next check converges to the foreign-mutation state",
  );
  checkPublishSequenceMonotonic(h, "dispatch-async");
}

async function proofDispatchSerialization(): Promise<void> {
  const bridge = new ControlledBridge();
  const gates: Array<{
    promise: Promise<string>;
    resolve: (v: string) => void;
  }> = [];
  bridge.hooks.dispatchPromise = (b) => {
    const capturedPromise = b.applyDispatch();
    const gate = deferred<string>();
    gates.push(gate);
    return gate.promise.then(() => capturedPromise);
  };
  const gw = createEditorGateway(bridge.asBridge());
  const h = harness(gw);
  bridge.emitSceneChanged = () => h.controller.onSceneChangedEvent();
  await h.controller.fetchSnapshot();

  const first = h.controller.dispatch({ command: "one" });
  const second = h.controller.dispatch({ command: "two" });
  await flush();
  check(
    bridge.calls.dispatch === 1,
    "serialize: second dispatch does not reach the bridge while the first is in flight",
  );
  gates[0].resolve("");
  await first;
  await flush();
  check(
    bridge.calls.dispatch === 2,
    "serialize: second dispatch starts only after the first published",
  );
  gates[1].resolve("");
  await second;
  await flush();
  checkPublishSequenceMonotonic(h, "serialize");
}

async function proofUnmount(): Promise<void> {
  // Unmount mid-fetch: the late observation publishes nothing.
  const bridge = new ControlledBridge();
  const snapGate = deferred<string>();
  bridge.hooks.snapshotPromise = () => snapGate.promise;
  const gw = createEditorGateway(bridge.asBridge());
  const h = harness(gw);
  const fetchPending = h.controller.fetchSnapshot();
  await flush();
  h.controller.unmount();
  snapGate.resolve(JSON.stringify(bridge.doc()));
  await fetchPending;
  check(
    h.published.length === 0 && h.errors.length === 0,
    "unmount-fetch: no publish and no error callback after unmount",
  );

  // Unmount mid-dispatch: the late result publishes nothing.
  const bridge2 = new ControlledBridge();
  const dispatchGate = deferred<string>();
  bridge2.hooks.dispatchPromise = async (b) => {
    const captured = b.applyDispatch();
    return dispatchGate.promise.then(() => captured);
  };
  const gw2 = createEditorGateway(bridge2.asBridge());
  const h2 = harness(gw2);
  const dispatchPending = h2.controller.dispatch({ command: "proof" });
  await flush();
  h2.controller.unmount();
  dispatchGate.resolve("");
  await dispatchPending;
  check(
    h2.published.length === 0,
    "unmount-dispatch: no publish after unmount",
  );
}

// ── run ────────────────────────────────────────────────────────────────

async function main(): Promise<void> {
  await proofObservationBracket();
  await proofControllerPublish();
  await proofOutOfOrderGuard();
  await proofDispatchSync();
  await proofDispatchAsyncFallback();
  await proofDispatchSerialization();
  await proofUnmount();
  __resetEditorGatewayForTests();
  console.log(`SCENE-OBSERVATION NODE PROOF: PASS (${assertions} assertions)`);
}

main().catch((error: unknown) => {
  console.error(error);
  process.exit(1);
});
