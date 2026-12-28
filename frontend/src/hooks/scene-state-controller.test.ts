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
 * - TASK-438 coherent lane: ONE bridge call per observation;
 *   foreign mutations landing just before/after the single Rust
 *   read never mismatch the pair; a mutation storm cannot make
 *   the coherent lane `unstable`; reload never reissues a token
 * - TASK-438 fallback: cannot-form-pair / malformed / throwing
 *   coherent envelopes fall back explicitly to the TASK-428
 *   bracket (legacy bridges without the export keep the bracket
 *   counts asserted above)
 * - TASK-462 session access: `contended`/`absent` envelopes retain
 *   the last known pair with a deduped warning and never run the
 *   collapsing legacy bracket; `poisoned` surfaces one persistent
 *   named error; recovery publishes one coherent pair; the valid
 *   empty pair (`access: "present"`, `"0:"`) still publishes
 * - TASK-505 custody: pending status typed at the gateway (absent/
 *   malformed never fabricate clear); known pending blocks dispatch
 *   before the bridge (`custody_pending`); explicit restore lands
 *   without repeating the command and republishes the restored
 *   document (other-scene origin preserves the focused view);
 *   failed restore retains origin, surfaces once, retry lands;
 *   second restore is clear; legacy bridges dispatch unchanged
 * - TASK-512 selection intent generations: event-based ABA and
 *   document-instance generations over the TASK-496 snapshot;
 *   Undo/Redo reconcile semantically against the CURRENT
 *   selection, never the dispatch-time one
 * - TASK-729 shared entity mutation: builder parity with both
 *   legacy wires (GUI + WebMCP), intent-dispatched effect matrix
 *   (confirmed/no_op/indeterminate/unconfirmed/malformed/error),
 *   `applyEntityMutation` lane discipline (observation failure
 *   and known custody dispatch NOTHING; exactly one dispatch on
 *   the completed lane) and the controller GUI lane (publishes
 *   + confirms with coherent before attribution)
 * - TASK-482 same-token recovery: a `contended` gap that heals
 *   with NO mutation (scalar token unchanged) still refetches
 *   once via `checkRevision`, clears the warning and republishes
 *   the coherent pair; persistent errors retain data deduped,
 *   stale pairs never clear the warning, and the legitimate
 *   empty pair publishes without error or perpetual refetch
 */

import {
  __resetEditorGatewayForTests,
  createEditorGateway,
  CUSTODY_PENDING_CODE,
  EXPORT_NOT_AVAILABLE_CODE,
  SESSION_POISONED_CODE,
  isExportUnavailableError,
  type CustodyStatus,
  type EditorGateway,
  type SceneObservation,
  type WindowWithBridge,
} from "../services/EditorGateway";
import {
  SceneStateController,
  applyEntityMutation,
  buildEntityMutationCommand,
  buildEntityMutationEnvelope,
  captureSelectionIntent,
  compareRevisionTokens,
  createdEntityTakesSelection,
  selectionAfterHistory,
  selectionAfterVerifiedDelete,
  selectionIntentChanged,
  selectionSetMoved,
  verifyAddComponentOutcome,
  verifyAddEffectOutcome,
  verifyComponentInDocument,
  verifyCreateEffectOutcome,
  verifyCreateEntityOutcome,
  verifyDeleteEffectOutcome,
  verifyDeleteEntitiesOutcome,
  verifyRemoveComponentEffectOutcome,
  verifyRenameEffectOutcome,
  verifyReparentEffectOutcome,
  verifyEntityMutationEffect,
  verifySetComponentFieldEffectOutcome,
  verifySetComponentFieldMultipleEffectOutcome,
  type DispatchResult as ControllerDispatchResult,
  type EntityMutationGatewayLike,
  type EntityMutationIntent,
  type SceneDocument,
  type SelectionIntentSnapshot,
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
  /** TASK-438: runs before the coherent pair is captured (a
   * mutation landing just before the single Rust read). */
  beforeObservationCapture?: (bridge: ControlledBridge) => void;
  /** TASK-438: runs after the coherent pair is captured but
   * before it returns (a mutation landing just after the read —
   * the returned pair must stay the captured coherent one). */
  afterObservationCapture?: (bridge: ControlledBridge) => void;
  /** TASK-438: override the raw coherent envelope (malformed /
   * cannot-form-pair lanes). */
  observationEnvelope?: (bridge: ControlledBridge) => unknown;
  throwOnObservation?: boolean;
  /** TASK-505: refuse the custody restore (StillPending lane). */
  failCustodyRestore?: boolean;
  /** TASK-505: override the raw custody-status answer. */
  custodyStatusEnvelope?: (bridge: ControlledBridge) => unknown;
  /** TASK-505: when false, a landed restore does not move the
   * FOCUSED scene counter (origin is another scene's slot). */
  custodyRestoreMutatesFocused?: boolean;
}

class ControlledBridge {
  sceneId = "proof-scene";
  counter = 1;
  calls = {
    snap: 0,
    rev: 0,
    dispatch: 0,
    obs: 0,
    custodyStatus: 0,
    custodyRestore: 0,
  };
  hooks: ControlledHooks = {};
  /** TASK-438: expose the single-read coherent export. */
  coherent = false;
  /** TASK-505: expose the custody exports + pending state. */
  custodyAvailable = false;
  custodyPending = false;
  custodyOriginPath: string | null = "proof-scene";
  custodySceneId: string | null = "proof-scene";
  custodyRevision = 7;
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

  /** TASK-437/438 reload model: the same scene is unloaded and
   * refocused in the same session. The slot counter is RETAINED
   * across the cycle (never reset), and the refocus itself bumps
   * it — so the reloaded observation carries a token never issued
   * before, exactly like `SceneFocus::focus` after `unfocus`. */
  reload(): void {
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
    if (this.custodyAvailable) {
      bridge.get_pending_custody_status = () => {
        this.calls.custodyStatus += 1;
        if (this.hooks.custodyStatusEnvelope) {
          return this.hooks.custodyStatusEnvelope(this) as string;
        }
        return this.custodyPending
          ? JSON.stringify({
              custody: "pending",
              origin_path: this.custodyOriginPath,
              scene_id: this.custodySceneId,
              revision: this.custodyRevision,
            })
          : JSON.stringify({ custody: "clear" });
      };
      bridge.restore_pending_detached_focus = () => {
        this.calls.custodyRestore += 1;
        if (!this.custodyPending) {
          return JSON.stringify({ custody: "clear" });
        }
        if (this.hooks.failCustodyRestore) {
          throw new Error(
            "pending detached focus could not be restored (focus conflict: origin scene was re-established); custody retained — restore again later, do not repeat the operation",
          );
        }
        this.custodyPending = false;
        if (this.hooks.custodyRestoreMutatesFocused !== false) {
          // Effective landing into the focused scene: its document
          // and history move, so the observation token advances.
          this.mutate();
        }
        this.emitSceneChanged?.();
        return JSON.stringify({ custody: "restored" });
      };
    }
    if (this.coherent) {
      bridge.get_scene_observation = () => {
        this.calls.obs += 1;
        if (this.hooks.throwOnObservation) {
          throw new Error("observation boom");
        }
        if (this.hooks.observationEnvelope) {
          return this.hooks.observationEnvelope(this) as string;
        }
        this.hooks.beforeObservationCapture?.(this);
        const captured = JSON.stringify({
          revision: this.token(),
          snapshot: this.doc(),
        });
        this.hooks.afterObservationCapture?.(this);
        return captured;
      };
    }
    return bridge;
  }
}

// ── recording controller harness ───────────────────────────────────────

interface Harness {
  controller: SceneStateController;
  published: SceneDocument[];
  errors: (string | null)[];
  custodyStates: CustodyStatus[];
}

function harness(gateway: EditorGateway): Harness {
  const published: SceneDocument[] = [];
  const errors: (string | null)[] = [];
  const custodyStates: CustodyStatus[] = [];
  const controller = new SceneStateController(gateway, {
    onScene: (document) => {
      if (document !== null) published.push(document);
    },
    onError: (message) => errors.push(message),
    onCustody: (status) => custodyStates.push(status),
  });
  return { controller, published, errors, custodyStates };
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

// ── TASK-438 coherent single-read scenarios ───────────────────────────

async function proofCoherentObservation(): Promise<void> {
  // Happy path: ONE bridge call total yields the coherent pair.
  const happy = new ControlledBridge();
  happy.coherent = true;
  const gwHappy = createEditorGateway(happy.asBridge());
  const obsHappy = await gwHappy.observeSceneSnapshot();
  check(obsHappy.status === "ok", "coherent-happy: observation ok");
  if (obsHappy.status === "ok") {
    check(
      obsHappy.revision === "1:proof-scene",
      "coherent-happy: revision token",
    );
    check(
      docTag(obsHappy.snapshot as SceneDocument) === 1,
      "coherent-happy: snapshot belongs to the token",
    );
  }
  check(
    happy.calls.obs === 1 && happy.calls.snap === 0 && happy.calls.rev === 0,
    `coherent-happy: exactly 1 bridge call (got obs=${happy.calls.obs} snap=${happy.calls.snap} rev=${happy.calls.rev})`,
  );

  // Reentrancy AFTER capture: a foreign mutation lands between the
  // single Rust read capturing its pair and the value returning.
  // The returned pair stays the captured coherent one; the NEXT
  // observation sees the mutation. Never a mismatched pair.
  const reentered = new ControlledBridge();
  reentered.coherent = true;
  let mutatedAfterCapture = false;
  reentered.hooks.afterObservationCapture = (b) => {
    if (!mutatedAfterCapture) {
      mutatedAfterCapture = true;
      b.mutate();
    }
  };
  const gwReentered = createEditorGateway(reentered.asBridge());
  const obsReentered = await gwReentered.observeSceneSnapshot();
  check(obsReentered.status === "ok", "coherent-reentry-after: observation ok");
  if (obsReentered.status === "ok") {
    check(
      obsReentered.revision === "1:proof-scene" &&
        docTag(obsReentered.snapshot as SceneDocument) === 1,
      "coherent-reentry-after: captured pair coherent, never mismatched",
    );
  }
  const obsReenteredNext = await gwReentered.observeSceneSnapshot();
  check(
    obsReenteredNext.status === "ok",
    "coherent-reentry-after: next observation ok",
  );
  if (obsReenteredNext.status === "ok") {
    check(
      obsReenteredNext.revision === "2:proof-scene" &&
        docTag(obsReenteredNext.snapshot as SceneDocument) === 2,
      "coherent-reentry-after: next observation sees the mutation",
    );
  }
  check(
    reentered.calls.obs === 2 &&
      reentered.calls.snap === 0 &&
      reentered.calls.rev === 0,
    `coherent-reentry-after: one call per observation (got obs=${reentered.calls.obs} snap=${reentered.calls.snap} rev=${reentered.calls.rev})`,
  );

  // Reentrancy BEFORE capture: the mutation lands just before the
  // single read; the pair is the newer coherent observation.
  const before = new ControlledBridge();
  before.coherent = true;
  let mutatedBefore = false;
  before.hooks.beforeObservationCapture = (b) => {
    if (!mutatedBefore) {
      mutatedBefore = true;
      b.mutate();
    }
  };
  const gwBefore = createEditorGateway(before.asBridge());
  const obsBefore = await gwBefore.observeSceneSnapshot();
  check(obsBefore.status === "ok", "coherent-reentry-before: ok");
  if (obsBefore.status === "ok") {
    check(
      obsBefore.revision === "2:proof-scene" &&
        docTag(obsBefore.snapshot as SceneDocument) === 2,
      "coherent-reentry-before: pair is the newer coherent observation",
    );
  }
  check(
    before.calls.obs === 1 && before.calls.snap === 0 && before.calls.rev === 0,
    "coherent-reentry-before: exactly one bridge call",
  );

  // Storm impossible on the coherent lane: a mutation before EVERY
  // capture still yields a coherent pair in one call — `unstable`
  // can only arise on the legacy bracket fallback.
  const storm = new ControlledBridge();
  storm.coherent = true;
  storm.hooks.beforeObservationCapture = (b) => b.mutate();
  const gwStorm = createEditorGateway(storm.asBridge());
  const obsStorm = await gwStorm.observeSceneSnapshot(3);
  check(obsStorm.status === "ok", "coherent-storm: single read never unstable");
  if (obsStorm.status === "ok") {
    const parsed = /^(\d+):/.exec(obsStorm.revision ?? "");
    check(
      parsed !== null &&
        Number(parsed[1]) === docTag(obsStorm.snapshot as SceneDocument),
      "coherent-storm: snapshot tag matches its token",
    );
  }
  check(
    storm.calls.obs === 1 && storm.calls.snap === 0 && storm.calls.rev === 0,
    "coherent-storm: exactly one bridge call",
  );

  // Reload (unload + refocus, TASK-437 counter retained): the
  // reloaded observation never reissues the pre-reload token and
  // publishes coherent through the controller.
  const reloading = new ControlledBridge();
  reloading.coherent = true;
  const gwReload = createEditorGateway(reloading.asBridge());
  const hReload = harness(gwReload);
  await hReload.controller.fetchSnapshot();
  checkCoherentPair(hReload, "coherent-reload: initial publish");
  const tokenBeforeReload = hReload.controller.getLastRevision();
  reloading.reload();
  await hReload.controller.fetchSnapshot();
  checkCoherentPair(hReload, "coherent-reload: post-reload publish");
  check(
    hReload.controller.getLastRevision() !== tokenBeforeReload,
    "coherent-reload: reloaded scene never reissues the observed token",
  );
  checkPublishSequenceMonotonic(hReload, "coherent-reload");

  // Cannot-form-pair envelope (the Rust serialization-failure
  // signal `{revision: null, snapshot: null}`) -> explicit legacy
  // bracket fallback; the pair still converges coherent.
  const cannotForm = new ControlledBridge();
  cannotForm.coherent = true;
  cannotForm.hooks.observationEnvelope = () =>
    JSON.stringify({ revision: null, snapshot: null });
  const gwCannotForm = createEditorGateway(cannotForm.asBridge());
  const obsFallback = await gwCannotForm.observeSceneSnapshot();
  check(
    obsFallback.status === "ok" &&
      obsFallback.revision === "1:proof-scene" &&
      docTag(obsFallback.snapshot as SceneDocument) === 1,
    "coherent-cannot-form: bracket fallback converges coherent",
  );
  check(
    cannotForm.calls.obs === 1 &&
      cannotForm.calls.snap === 1 &&
      cannotForm.calls.rev === 2,
    `coherent-cannot-form: 1 coherent attempt + bracket (got obs=${cannotForm.calls.obs} snap=${cannotForm.calls.snap} rev=${cannotForm.calls.rev})`,
  );

  // Malformed envelope (non-JSON) -> same explicit fallback.
  const malformed = new ControlledBridge();
  malformed.coherent = true;
  malformed.hooks.observationEnvelope = () => "not-json";
  const gwMalformed = createEditorGateway(malformed.asBridge());
  const obsMalformed = await gwMalformed.observeSceneSnapshot();
  check(
    obsMalformed.status === "ok" &&
      docTag(obsMalformed.snapshot as SceneDocument) === 1,
    "coherent-malformed: bracket fallback converges coherent",
  );
  check(
    malformed.calls.obs === 1 &&
      malformed.calls.snap === 1 &&
      malformed.calls.rev === 2,
    "coherent-malformed: legacy bracket used",
  );

  // Throwing coherent binding -> bracket fallback (the throw is
  // not swallowed into a guessed pair; the legacy lane decides).
  const throwing = new ControlledBridge();
  throwing.coherent = true;
  throwing.hooks.throwOnObservation = true;
  const gwThrowing = createEditorGateway(throwing.asBridge());
  const obsThrowing = await gwThrowing.observeSceneSnapshot();
  check(
    obsThrowing.status === "ok",
    "coherent-throw: bracket fallback converges",
  );
  check(
    throwing.calls.obs === 1 &&
      throwing.calls.snap === 1 &&
      throwing.calls.rev === 2,
    "coherent-throw: fallback bracket calls",
  );
}

// ── TASK-442: export-unavailable polling + Add Component verification ─

async function proofUnavailablePolling(): Promise<void> {
  // Capability lane: every scene-read binding absent. The gateway
  // identifies it with the stable unavailable code (not a generic
  // error), the controller surfaces it ONCE across repeated poll
  // ticks, and restoring the bindings recovers cleanly: publish +
  // exactly one clear, no repeated error afterwards.
  const bridge = new ControlledBridge();
  const bridgeObj = bridge.asBridge();
  const savedSnapshot = bridgeObj.get_scene_snapshot;
  const savedRevision = bridgeObj.get_scene_revision;
  const obj = bridgeObj as unknown as Record<string, unknown>;
  delete obj.get_scene_snapshot;
  delete obj.get_scene_revision;
  const gw = createEditorGateway(bridgeObj);
  const obs = await gw.observeSceneSnapshot();
  check(obs.status === "error", "unavailable: observation is error");
  if (obs.status === "error") {
    check(
      obs.code === EXPORT_NOT_AVAILABLE_CODE,
      `unavailable: stable code (got ${String(obs.code)})`,
    );
    check(
      obs.error.includes("not available"),
      "unavailable: historical message preserved",
    );
  }
  check(
    isExportUnavailableError("wasm export not available"),
    "unavailable-classifier: text fallback true",
  );
  check(
    !isExportUnavailableError("kernel error: boom"),
    "unavailable-classifier: mutation failure is not unavailable",
  );
  check(
    isExportUnavailableError(undefined, EXPORT_NOT_AVAILABLE_CODE),
    "unavailable-classifier: code alone true",
  );

  const h = harness(gw);
  await h.controller.fetchSnapshot();
  await h.controller.fetchSnapshot();
  await h.controller.fetchSnapshot();
  check(
    h.published.length === 0,
    "unavailable-poll: nothing published while bindings absent",
  );
  const surfaced = h.errors.filter((e) => e !== null);
  check(
    surfaced.length === 1,
    `unavailable-poll: identical error surfaced exactly once across 3 polls (got ${surfaced.length}: ${JSON.stringify(h.errors)})`,
  );

  // Recovery: bindings reappear on the SAME live bridge object;
  // the next revision check publishes and clears the error once.
  bridgeObj.get_scene_snapshot = savedSnapshot;
  bridgeObj.get_scene_revision = savedRevision;
  await h.controller.checkRevision();
  check(
    h.published.length === 1,
    "unavailable-recovery: document published after bindings return",
  );
  checkCoherentPair(h, "unavailable-recovery");
  check(
    h.errors[h.errors.length - 1] === null,
    "unavailable-recovery: surfaced error cleared on publish",
  );
  const errorsAfterRecovery = h.errors.length;
  await h.controller.fetchSnapshot();
  check(
    h.errors.length === errorsAfterRecovery &&
      h.errors.filter((e) => e !== null).length === 1,
    "unavailable-recovery: no error re-emitted after recovery",
  );

  // Generic repeated failure also dedupes, and re-surfaces after a
  // successful publish cleared it (cause identity resets).
  const failing = new ControlledBridge();
  failing.hooks.throwOnSnapshot = true;
  const gwFail = createEditorGateway(failing.asBridge());
  const hFail = harness(gwFail);
  await hFail.controller.fetchSnapshot();
  await hFail.controller.fetchSnapshot();
  await hFail.controller.fetchSnapshot();
  check(
    hFail.errors.filter((e) => e !== null).length === 1,
    "error-dedupe: repeated snapshot failure surfaced once",
  );
  failing.hooks.throwOnSnapshot = false;
  await hFail.controller.fetchSnapshot();
  check(
    hFail.published.length === 1 &&
      hFail.errors[hFail.errors.length - 1] === null,
    "error-dedupe: success clears the surfaced error",
  );
  failing.hooks.throwOnSnapshot = true;
  await hFail.controller.fetchSnapshot();
  check(
    hFail.errors.filter((e) => e !== null).length === 2,
    "error-dedupe: same cause surfaces again after recovery cleared it",
  );
}

// ── TASK-462: session busy vs scene empty ─────────────────────────────

async function proofSessionAccess462(): Promise<void> {
  // The coherent envelope names the session access state: a valid
  // read publishes; `contended`/`absent` publish NOTHING (the last
  // known pair is retained, a warning is surfaced once, and the
  // legacy bracket never runs — its collapsing reads would
  // publish an empty pair as scene state); `poisoned` surfaces as
  // a persistent named error; recovery publishes the next
  // coherent pair and clears the warning. A genuinely unfocused
  // scene (`access: "present"`, empty pair) still publishes.
  const bridge = new ControlledBridge();
  bridge.coherent = true;
  const gw = createEditorGateway(bridge.asBridge());
  const h = harness(gw);

  await h.controller.fetchSnapshot();
  check(h.published.length === 1, "462-valid: document published");
  checkCoherentPair(h, "462-valid");

  const legacyCallsBefore = bridge.calls.rev + bridge.calls.snap;
  bridge.hooks.observationEnvelope = () =>
    JSON.stringify({ revision: null, snapshot: null, access: "contended" });
  const obsContended = await gw.observeSceneSnapshot();
  check(
    obsContended.status === "contended",
    "462-contended: observation named contended, not ok-empty",
  );
  if (obsContended.status === "contended") {
    check(
      obsContended.access === "contended",
      "462-contended: access kind preserved",
    );
  }
  check(
    bridge.calls.rev + bridge.calls.snap === legacyCallsBefore,
    "462-contended: legacy bracket never ran (no collapsing reads)",
  );
  await h.controller.fetchSnapshot();
  await h.controller.fetchSnapshot();
  check(
    h.published.length === 1,
    "462-contended: last known document retained, nothing published",
  );
  check(
    h.controller.getLastRevision() === "1:proof-scene",
    "462-contended: last revision retained",
  );
  check(
    h.errors.filter((e) => e !== null).length === 1 &&
      (h.errors[h.errors.length - 1] ?? "").includes("busy"),
    "462-contended: busy warning surfaced exactly once across polls",
  );

  bridge.hooks.observationEnvelope = () =>
    JSON.stringify({ revision: null, snapshot: null, access: "absent" });
  const obsAbsent = await gw.observeSceneSnapshot();
  check(
    obsAbsent.status === "contended" && obsAbsent.access === "absent",
    "462-absent: observation named contended/absent",
  );
  await h.controller.fetchSnapshot();
  check(
    h.published.length === 1 && h.errors.filter((e) => e !== null).length === 2,
    "462-absent: still nothing published, new cause surfaced",
  );

  bridge.hooks.observationEnvelope = () =>
    JSON.stringify({ revision: null, snapshot: null, access: "poisoned" });
  const obsPoisoned = await gw.observeSceneSnapshot();
  check(
    obsPoisoned.status === "error",
    "462-poisoned: named failure, not empty",
  );
  if (obsPoisoned.status === "error") {
    check(
      obsPoisoned.code === SESSION_POISONED_CODE,
      `462-poisoned: stable code (got ${String(obsPoisoned.code)})`,
    );
  }
  await h.controller.fetchSnapshot();
  await h.controller.fetchSnapshot();
  check(
    h.published.length === 1 &&
      h.controller.getLastRevision() === "1:proof-scene",
    "462-poisoned: last known pair retained across repeated polls",
  );
  check(
    h.errors.filter((e) => e !== null).length === 3,
    "462-poisoned: persistent failure surfaced once (deduped)",
  );

  // Recovery: session serves again after a mutation — the next
  // publish is ONE coherent pair at the new revision, error cleared.
  delete bridge.hooks.observationEnvelope;
  bridge.mutate();
  await h.controller.fetchSnapshot();
  check(h.published.length === 2, "462-recovery: new pair published");
  checkCoherentPair(h, "462-recovery");
  check(
    h.errors[h.errors.length - 1] === null,
    "462-recovery: surfaced warning cleared on publish",
  );

  // Genuine absence: present access with the empty pair is a valid
  // `ok` observation and publishes (revision "0:") — the state the
  // contended lane must never fabricate.
  const emptyBridge = new ControlledBridge();
  emptyBridge.coherent = true;
  emptyBridge.hooks.observationEnvelope = () =>
    JSON.stringify({ revision: "0:", snapshot: null, access: "present" });
  const gwEmpty = createEditorGateway(emptyBridge.asBridge());
  const obsEmpty = await gwEmpty.observeSceneSnapshot();
  check(
    obsEmpty.status === "ok" &&
      obsEmpty.snapshot === null &&
      obsEmpty.revision === "0:",
    "462-absence: valid empty pair observes ok",
  );
  const hEmpty = harness(gwEmpty);
  await hEmpty.controller.fetchSnapshot();
  check(
    hEmpty.controller.getLastRevision() === "0:" &&
      hEmpty.errors.filter((e) => e !== null).length === 0,
    "462-absence: empty pair published without error",
  );
}

async function proofAddComponentVerification(): Promise<void> {
  const typeId = "editor.Name";

  // 1) Dispatch binding absent: capability unavailable lane.
  {
    const bridge = new ControlledBridge();
    const bridgeObj = bridge.asBridge();
    delete (bridgeObj as unknown as Record<string, unknown>).dispatch_command;
    const gw = createEditorGateway(bridgeObj);
    const h = harness(gw);
    const result = await h.controller.dispatch({ command: "add" });
    check(
      result.code === EXPORT_NOT_AVAILABLE_CODE &&
        (result.error ?? "").includes("not available"),
      `add-unavailable: gateway result carries the lane code (got code=${String(result.code)} error=${String(result.error)})`,
    );
    const outcome = verifyAddComponentOutcome(result, "doc", typeId, {});
    check(
      !outcome.ok && outcome.unavailable,
      "add-unavailable: verified outcome is unavailable, not a mutation failure",
    );
  }

  // 2) Typed core rejection: cause + code preserved, not unavailable.
  {
    const bridge = new ControlledBridge();
    bridge.hooks.dispatchPromise = async () => {
      throw new Error(
        JSON.stringify({
          code: "unknown_entity",
          message: "entity gone: xyz",
        }),
      );
    };
    const gw = createEditorGateway(bridge.asBridge());
    const h = harness(gw);
    const result = await h.controller.dispatch({ command: "add" });
    check(
      result.code === "unknown_entity" && result.error === "entity gone: xyz",
      `add-typed-failure: code+cause parsed (got code=${String(result.code)} error=${String(result.error)})`,
    );
    const outcome = verifyAddComponentOutcome(result, "doc", typeId, {});
    check(
      !outcome.ok &&
        !outcome.unavailable &&
        outcome.cause === "entity gone: xyz",
      "add-typed-failure: outcome keeps verbatim cause",
    );
  }

  // 3) Legacy plain-text core rejection: text preserved verbatim.
  {
    const bridge = new ControlledBridge();
    bridge.hooks.dispatchPromise = async () => {
      throw new Error("kernel error: boom");
    };
    const gw = createEditorGateway(bridge.asBridge());
    const h = harness(gw);
    const result = await h.controller.dispatch({ command: "add" });
    const outcome = verifyAddComponentOutcome(result, "doc", typeId, {});
    check(
      result.error === "kernel error: boom" &&
        !outcome.ok &&
        !outcome.unavailable &&
        outcome.cause === "kernel error: boom",
      "add-plain-failure: legacy cause preserved, classified as mutation failure",
    );
  }

  // 4) No-error result WITHOUT a snapshot: previously silent
  //    success. TASK-508 supersedes the old expectation (the
  //    result used to reach the handler error-free and only the
  //    verifier rejected it): the gateway frontier now rejects
  //    the malformed shape itself with a typed cause, and the
  //    verifier keeps that cause verbatim.
  {
    const bridge = new ControlledBridge();
    bridge.hooks.dispatchPromise = async () => "{}";
    const gw = createEditorGateway(bridge.asBridge());
    const h = harness(gw);
    const result = await h.controller.dispatch({ command: "add" });
    check(
      result.code === "malformed_dispatch_result" &&
        (result.error ?? "").includes("malformed dispatch result"),
      "add-no-snapshot: {} shape rejected at the frontier as malformed_dispatch_result (TASK-508)",
    );
    const outcome = verifyAddComponentOutcome(result, "doc", typeId, {});
    check(
      !outcome.ok &&
        !outcome.unavailable &&
        /malformed dispatch result/.test(outcome.cause),
      `add-no-snapshot: verifier keeps the malformed cause, not verified (got ${!outcome.ok ? outcome.cause : "ok"})`,
    );
  }

  // 5) Snapshot present, entity present, component absent.
  {
    const bridge = new ControlledBridge();
    bridge.hooks.dispatchPromise = async (b) => b.applyDispatch();
    const gw = createEditorGateway(bridge.asBridge());
    const h = harness(gw);
    const result = await h.controller.dispatch({ command: "add" });
    const outcome = verifyAddComponentOutcome(result, "doc", typeId, {});
    check(
      !outcome.ok && /not present on entity/.test(outcome.cause),
      "add-absent-component: failure names the missing component",
    );
  }

  // 6) Component present without materialized values object.
  {
    const bridge = new ControlledBridge();
    bridge.hooks.dispatchPromise = async () =>
      JSON.stringify({
        inverse: null,
        snapshot: {
          version: "0.1",
          scene_id: "proof-scene",
          name: "proof-scene",
          entities: [
            { id: "doc", name: "x", components: [{ type_id: typeId }] },
          ],
        },
      });
    const gw = createEditorGateway(bridge.asBridge());
    const h = harness(gw);
    const result = await h.controller.dispatch({ command: "add" });
    const outcome = verifyAddComponentOutcome(result, "doc", typeId, {});
    check(
      !outcome.ok && /no materialized field values/.test(outcome.cause),
      "add-no-values: failure names the missing field values",
    );
  }

  // 7) Happy path: component + materialized fields + requested
  //    fields verified in the returned document.
  {
    const bridge = new ControlledBridge();
    bridge.hooks.dispatchPromise = async () =>
      JSON.stringify({
        inverse: null,
        snapshot: {
          version: "0.1",
          scene_id: "proof-scene",
          name: "proof-scene",
          entities: [
            {
              id: "doc",
              name: "x",
              components: [{ type_id: typeId, values: { name: "" } }],
            },
          ],
        },
      });
    const gw = createEditorGateway(bridge.asBridge());
    const h = harness(gw);
    const result = await h.controller.dispatch({ command: "add" });
    const outcome = verifyAddComponentOutcome(result, "doc", typeId, {});
    check(
      outcome.ok && outcome.component.fieldNames.join(",") === "name",
      "add-happy: verified with materialized field list",
    );
    const withRequested = verifyAddComponentOutcome(result, "doc", typeId, {
      name: "",
    });
    check(
      withRequested.ok,
      "add-happy: requested field verified with equal value",
    );
    // TASK-460: a present-but-DIFFERENT value must fail (the
    // auditor's A/B probe: requested "Hero", returned "").
    const withDifferent = verifyAddComponentOutcome(result, "doc", typeId, {
      name: "Hero",
    });
    check(
      !withDifferent.ok &&
        /differs from the requested value/.test(withDifferent.cause),
      "add-happy: requested field with different returned value fails",
    );
    const missingField = verifyAddComponentOutcome(result, "doc", typeId, {
      missing: 1,
    });
    check(
      !missingField.ok && /missing requested field/.test(missingField.cause),
      "add-happy: absent requested field fails verification",
    );
    const wrongEntity = verifyAddComponentOutcome(result, "ghost", typeId, {});
    check(
      !wrongEntity.ok &&
        /not present in the returned document/.test(wrongEntity.cause),
      "add-happy: absent entity fails verification",
    );
  }

  // 8) Invalid JSON dispatch result: decode failure keeps its
  //    historical cause text and never verifies as success.
  {
    const bridge = new ControlledBridge();
    bridge.hooks.dispatchPromise = async () => "not-json";
    const gw = createEditorGateway(bridge.asBridge());
    const h = harness(gw);
    const result = await h.controller.dispatch({ command: "add" });
    const outcome = verifyAddComponentOutcome(result, "doc", typeId, {});
    check(
      result.error === "non-JSON dispatch result: not-json" &&
        !outcome.ok &&
        !outcome.unavailable,
      "add-decode-failure: cause preserved, not success, not unavailable",
    );
  }

  // 9) Asset-lane document shape (entities keyed by `local_id`).
  {
    const outcome = verifyComponentInDocument(
      {
        entities: [
          {
            local_id: "root",
            components: [
              {
                type_id: "editor.Sprite2D",
                values: { asset: "", anchor: "Center" },
              },
            ],
          },
        ],
      },
      "root",
      "editor.Sprite2D",
      { idKey: "local_id" },
    );
    check(
      outcome.ok && outcome.component.fieldNames.join(",") === "asset,anchor",
      "add-asset-lane: local_id document verifies",
    );
  }

  // 10) TASK-460: requested VALUES are compared (auditor R8-B
  //     A/B probe), on BOTH identity lanes. Normalization agreed
  //     with the Rust core: requested values are stored verbatim;
  //     the core only inserts schema defaults / Sprite2D material
  //     keys for ABSENT fields, so extra returned keys are never
  //     compared and no coercion is accepted.
  {
    const sceneDoc = (
      values: unknown,
      compTypeId: string = typeId,
    ): SceneDocument => ({
      version: "0.1",
      scene_id: "proof-scene",
      name: "proof-scene",
      entities: [
        {
          id: "doc",
          name: "x",
          components: [{ type_id: compTypeId, values }],
        },
      ],
    });
    const assetDoc = (values: unknown): unknown => ({
      entities: [
        { local_id: "root", components: [{ type_id: typeId, values }] },
      ],
    });

    // A vs B by scene id: rejected, cause names field + both values.
    const abId = verifyAddComponentOutcome(
      { snapshot: sceneDoc({ name: "B" }) },
      "doc",
      typeId,
      { name: "A" },
    );
    check(
      !abId.ok &&
        /field "name" differs from the requested value/.test(abId.cause) &&
        abId.cause.includes('requested "A"') &&
        abId.cause.includes('returned "B"'),
      `task460-ab-id: A/B rejected by id (got ${!abId.ok ? abId.cause : "ok"})`,
    );

    // A vs B by local_id (asset lane): rejected the same way.
    const abLocal = verifyComponentInDocument(
      assetDoc({ name: "B" }),
      "root",
      typeId,
      { idKey: "local_id", requestedValues: { name: "A" } },
    );
    check(
      !abLocal.ok && /differs from the requested value/.test(abLocal.cause),
      "task460-ab-local: A/B rejected by local_id",
    );

    // Exact match verifies on both lanes.
    check(
      verifyAddComponentOutcome(
        { snapshot: sceneDoc({ name: "A" }) },
        "doc",
        typeId,
        { name: "A" },
      ).ok,
      "task460-exact-id: equal requested value verifies",
    );
    check(
      verifyComponentInDocument(assetDoc({ name: "A" }), "root", typeId, {
        idKey: "local_id",
        requestedValues: { name: "A" },
      }).ok,
      "task460-exact-local: equal requested value verifies by local_id",
    );

    // Schema-materialized extras are never compared: requested
    // subset equal + default/material keys present verifies;
    // nested object key order is irrelevant.
    check(
      verifyAddComponentOutcome(
        {
          snapshot: sceneDoc({
            name: "A",
            material_preset: "None",
            material_intensity: 0.85,
          }),
        },
        "doc",
        typeId,
        { name: "A" },
      ).ok,
      "task460-extras: materialized extra keys ignored",
    );
    check(
      verifyAddComponentOutcome(
        {
          snapshot: sceneDoc(
            { translation: { y: 0, x: 0 } },
            "editor.Transform2D",
          ),
        },
        "doc",
        "editor.Transform2D",
        { translation: { x: 0, y: 0 } },
      ).ok,
      "task460-nested-order: nested key order irrelevant",
    );

    // Valid fieldless types: {} values verify with no request;
    // null values verify only when nothing was requested.
    const fieldless = verifyAddComponentOutcome(
      { snapshot: sceneDoc({}) },
      "doc",
      typeId,
      {},
    );
    check(
      fieldless.ok && fieldless.component.fieldNames.length === 0,
      "task460-fieldless: empty values + empty request verifies",
    );
    const nullFieldless = verifyComponentInDocument(
      assetDoc(null),
      "root",
      typeId,
      { idKey: "local_id" },
    );
    check(
      nullFieldless.ok && nullFieldless.component.fieldNames.length === 0,
      "task460-null-fieldless: null values + empty request verifies",
    );
    check(
      !verifyComponentInDocument(assetDoc(null), "root", typeId, {
        idKey: "local_id",
        requestedValues: { name: "x" },
      }).ok,
      "task460-null-requested: null values never satisfy a requested field",
    );

    // No coercion: "1" != 1; the LogicBinding shape {asset_id,
    // version: 1} verifies only with the exact int returned.
    check(
      !verifyAddComponentOutcome(
        { snapshot: sceneDoc({ version: "1" }, "editor.LogicBinding") },
        "doc",
        "editor.LogicBinding",
        { version: 1 },
      ).ok,
      'task460-no-coercion: string "1" does not equal requested 1',
    );
    check(
      verifyAddComponentOutcome(
        {
          snapshot: sceneDoc(
            { asset_id: "r1", version: 1 },
            "editor.LogicBinding",
          ),
        },
        "doc",
        "editor.LogicBinding",
        { asset_id: "r1", version: 1 },
      ).ok,
      "task460-logicbinding: exact requested shape verifies",
    );

    // Arrays are order-sensitive; nested mismatch rejects;
    // `undefined` requested entries request nothing (JSON wire).
    check(
      !verifyAddComponentOutcome(
        { snapshot: sceneDoc({ path: [2, 1] }) },
        "doc",
        typeId,
        { path: [1, 2] },
      ).ok,
      "task460-array-order: reordered array rejected",
    );
    check(
      !verifyAddComponentOutcome(
        {
          snapshot: sceneDoc(
            { translation: { x: 0, y: 0 } },
            "editor.Transform2D",
          ),
        },
        "doc",
        "editor.Transform2D",
        { translation: { x: 1, y: 0 } },
      ).ok,
      "task460-nested-mismatch: nested value difference rejected",
    );
    check(
      verifyAddComponentOutcome(
        { snapshot: sceneDoc({ name: "B" }) },
        "doc",
        typeId,
        { name: undefined },
      ).ok,
      "task460-undefined-request: undefined entry requests nothing",
    );
  }
}

async function proofEntityMutationVerification472(): Promise<void> {
  const docWith = (...ids: string[]): SceneDocument =>
    ({
      version: "0.1",
      scene_id: "proof472",
      name: "Proof472",
      entities: ids.map((id) => ({ id, name: id, components: [] })),
    }) as SceneDocument;

  // Create: verified only when the new id is in the snapshot.
  check(
    verifyCreateEntityOutcome({ snapshot: docWith("a", "ent_new") }, "ent_new")
      .ok,
    "472-create-ok: created entity present in returned document verifies",
  );
  const createErr = verifyCreateEntityOutcome(
    { error: "kernel error: boom" },
    "ent_new",
  );
  check(
    !createErr.ok &&
      !createErr.unavailable &&
      createErr.cause === "kernel error: boom",
    "472-create-error: explicit rejection keeps its verbatim cause",
  );
  const createUnavail = verifyCreateEntityOutcome(
    { error: "wasm export not available", code: EXPORT_NOT_AVAILABLE_CODE },
    "ent_new",
  );
  check(
    !createUnavail.ok && createUnavail.unavailable,
    "472-create-unavailable: missing binding is the unavailable lane, not a mutation failure",
  );
  check(
    !verifyCreateEntityOutcome({}, "ent_new").ok,
    "472-create-no-snapshot: no-error reply without a snapshot is not verified",
  );
  const createNoEffect = verifyCreateEntityOutcome(
    { snapshot: docWith("a") },
    "ent_new",
  );
  check(
    !createNoEffect.ok &&
      !createNoEffect.unavailable &&
      createNoEffect.cause.includes("ent_new") &&
      createNoEffect.cause.includes("not present"),
    "472-create-no-effect: no-error reply without the entity in the document is rejected",
  );
  check(
    !verifyCreateEntityOutcome(
      { snapshot: { entities: "nope" } as unknown as SceneDocument },
      "ent_new",
    ).ok,
    "472-create-malformed: snapshot without an entities array is not verified",
  );

  // Delete (single + batch): verified only when every id is gone.
  check(
    verifyDeleteEntitiesOutcome({ snapshot: docWith("b") }, ["a"]).ok,
    "472-delete-ok: deleted entity absent from returned document verifies",
  );
  const deleteErr = verifyDeleteEntitiesOutcome(
    { error: "kernel error: boom" },
    ["a"],
  );
  check(
    !deleteErr.ok &&
      !deleteErr.unavailable &&
      deleteErr.cause === "kernel error: boom",
    "472-delete-error: explicit rejection keeps its verbatim cause",
  );
  check(
    !verifyDeleteEntitiesOutcome({}, ["a"]).ok,
    "472-delete-no-snapshot: no-error reply without a snapshot is not verified",
  );
  const deleteNoEffect = verifyDeleteEntitiesOutcome(
    { snapshot: docWith("a", "b") },
    ["a"],
  );
  check(
    !deleteNoEffect.ok &&
      deleteNoEffect.cause.includes('"a"') &&
      deleteNoEffect.cause.includes("still present"),
    "472-delete-no-effect: entity still in the returned document is rejected",
  );
  check(
    verifyDeleteEntitiesOutcome({ snapshot: docWith("c") }, ["a", "b"]).ok,
    "472-batch-delete-ok: every batch id absent verifies",
  );
  const batchPartial = verifyDeleteEntitiesOutcome(
    { snapshot: docWith("b", "c") },
    ["a", "b"],
  );
  check(
    !batchPartial.ok &&
      batchPartial.cause.includes('"b"') &&
      !batchPartial.cause.includes('"a"'),
    "472-batch-delete-partial: a survivor id rejects the batch and is named",
  );
}

// ── TASK-508: dispatch result form + effect confirmation ─────────────

async function proofDispatchEffect508(): Promise<void> {
  const doc = (entities: unknown[]): SceneDocument =>
    ({
      version: "1",
      scene_id: "proof508",
      name: "Proof508",
      entities,
    }) as SceneDocument;
  const ent = (id: string, name: string, extra: object = {}) => ({
    id,
    name,
    components: [] as unknown[],
    ...extra,
  });
  const ok = (
    snapshot: SceneDocument,
    revision: string | null,
    type = "RenameEntity",
  ): ControllerDispatchResult => ({
    inverse: { type },
    snapshot,
    revision,
  });

  // Controller gate: a stub gateway's malformed result is a typed
  // error and publishes nothing (the pre-508 controller handed {}
  // back as an apparent success).
  const gateDoc = doc([ent("doc", "rev-1")]);
  let gateResult: unknown = {};
  const gateGateway = {
    observeSceneSnapshot: async () => ({
      status: "ok" as const,
      snapshot: gateDoc,
      revision: "1:proof508",
    }),
    dispatchCommand: async () => gateResult,
  } as unknown as EditorGateway;
  const gateHarness = harness(gateGateway);
  await gateHarness.controller.fetchSnapshot();
  const publishedBefore = gateHarness.published.length;
  const gateMalformed = await gateHarness.controller.dispatch({
    command: "x",
  });
  check(
    gateMalformed.code === "malformed_dispatch_result" &&
      (gateMalformed.error ?? "").includes("malformed dispatch result"),
    "508-gate-empty: {} from a gateway becomes typed malformed error, not success",
  );
  check(
    gateHarness.published.length === publishedBefore,
    "508-gate-empty: malformed result publishes nothing",
  );
  gateResult = "unrelated";
  const gateString = await gateHarness.controller.dispatch({ command: "x" });
  check(
    gateString.code === "malformed_dispatch_result",
    "508-gate-string: bare-string result becomes typed malformed error",
  );

  // Rename: confirmed / sin efecto / no-op / indeterminado.
  const afterRename = doc([ent("e", "After")]);
  check(
    verifyRenameEffectOutcome(ok(afterRename, "2:proof508"), "e", "After")
      .kind === "confirmed",
    "508-rename-ok: new name in snapshot confirms",
  );
  const renameNoEffect = verifyRenameEffectOutcome(
    ok(doc([ent("e", "Before")]), "2:proof508"),
    "e",
    "After",
  );
  check(
    renameNoEffect.kind === "unconfirmed" &&
      renameNoEffect.cause.includes("sin efecto"),
    "508-rename-no-effect: old name in snapshot is unconfirmed (sin efecto), never success",
  );
  check(
    verifyRenameEffectOutcome({} as ControllerDispatchResult, "e", "After")
      .kind === "malformed",
    "508-rename-malformed: {} is malformed, not confirmed",
  );
  const renameErr = verifyRenameEffectOutcome(
    { error: "wasm export not available", code: "export_not_available" },
    "e",
    "After",
  );
  check(
    renameErr.kind === "error" && renameErr.unavailable,
    "508-rename-unavailable: missing binding stays the unavailable lane",
  );
  const beforeNamed = { snapshot: afterRename, revision: "1:proof508" };
  const renameNoOp = verifyRenameEffectOutcome(
    ok(afterRename, "1:proof508"),
    "e",
    "After",
    beforeNamed,
  );
  check(
    renameNoOp.kind === "no_op" &&
      renameNoOp.cause.includes("legitimate no-op"),
    "508-rename-no-op: already named + revision unchanged is a legitimate no-op",
  );
  check(
    verifyRenameEffectOutcome(ok(afterRename, null), "e", "After", beforeNamed)
      .kind === "indeterminate",
    "508-rename-indeterminate: already named + unknown revision cannot be attributed",
  );
  check(
    verifyRenameEffectOutcome(
      ok(afterRename, "2:proof508"),
      "e",
      "After",
      beforeNamed,
    ).kind === "confirmed",
    "508-rename-advanced: already named + advanced revision confirms the application",
  );

  // Reparent / remove / set-field / set-multiple postconditions.
  check(
    verifyReparentEffectOutcome(
      ok(
        doc([ent("e", "E", { parent: "p1" })]),
        "2:proof508",
        "ReparentEntity",
      ),
      "e",
      "p1",
    ).kind === "confirmed",
    "508-reparent-ok: requested parent in snapshot confirms",
  );
  check(
    verifyReparentEffectOutcome(
      ok(doc([ent("e", "E")]), "2:proof508", "ReparentEntity"),
      "e",
      "p1",
    ).kind === "unconfirmed",
    "508-reparent-no-effect: still at root is unconfirmed",
  );
  const withSprite = (id: string) =>
    ent(id, id, {
      components: [{ type_id: "Sprite2D", values: { tint: "red" } }],
    });
  check(
    verifyRemoveComponentEffectOutcome(
      ok(doc([ent("e", "E")]), "2:proof508", "RemoveComponent"),
      "e",
      "Sprite2D",
    ).kind === "confirmed",
    "508-remove-ok: component gone from snapshot confirms",
  );
  check(
    verifyRemoveComponentEffectOutcome(
      ok(doc([withSprite("e")]), "2:proof508", "RemoveComponent"),
      "e",
      "Sprite2D",
    ).kind === "unconfirmed",
    "508-remove-no-effect: component still present is unconfirmed",
  );
  const withTransform = (id: string, x: number) =>
    ent(id, id, {
      components: [
        { type_id: "Transform2D", values: { translation: { x, y: 0 } } },
      ],
    });
  check(
    verifySetComponentFieldEffectOutcome(
      ok(doc([withTransform("e", 9)]), "2:proof508", "SetComponentField"),
      "e",
      "Transform2D",
      "translation.x",
      9,
    ).kind === "confirmed",
    "508-set-field-ok: nested dotted value in snapshot confirms",
  );
  check(
    verifySetComponentFieldEffectOutcome(
      ok(doc([withTransform("e", 0)]), "2:proof508", "SetComponentField"),
      "e",
      "Transform2D",
      "translation.x",
      9,
    ).kind === "unconfirmed",
    "508-set-field-no-effect: unchanged nested value is unconfirmed",
  );
  check(
    verifySetComponentFieldMultipleEffectOutcome(
      ok(
        doc([withTransform("a", 9), withTransform("b", 0)]),
        "2:proof508",
        "SetComponentFieldOnMultiple",
      ),
      ["a", "b"],
      "Transform2D",
      "translation.x",
      9,
    ).kind === "unconfirmed",
    "508-set-multiple-partial: one entity without the value rejects the batch effect",
  );

  // Create/delete/add effect kinds (alta/update/delete, AC2).
  check(
    verifyCreateEffectOutcome(
      ok(doc([ent("new", "N")]), "2:proof508", "CreateEntity"),
      "new",
    ).kind === "confirmed",
    "508-create-ok: created id in snapshot confirms",
  );
  check(
    verifyCreateEffectOutcome(
      ok(doc([ent("new", "N")]), "2:proof508", "CreateEntity"),
      "new",
      { snapshot: doc([ent("new", "N")]), revision: "1:proof508" },
    ).kind === "indeterminate",
    "508-create-already-present: id present before dispatch is indeterminate",
  );
  check(
    verifyDeleteEffectOutcome(
      ok(doc([ent("b", "B")]), "2:proof508", "DeleteEntity"),
      ["a"],
    ).kind === "confirmed",
    "508-delete-ok: entity absent in snapshot confirms",
  );
  check(
    verifyDeleteEffectOutcome(
      ok(doc([ent("b", "B")]), "1:proof508", "DeleteEntity"),
      ["a"],
      { snapshot: doc([ent("b", "B")]), revision: "1:proof508" },
    ).kind === "no_op",
    "508-delete-no-op: already absent + revision unchanged is a legitimate no-op",
  );
  check(
    verifyAddEffectOutcome(
      ok(doc([withSprite("e")]), "2:proof508", "AddComponent"),
      "e",
      "Sprite2D",
      { tint: "red" },
    ).kind === "confirmed",
    "508-add-ok: component with requested values in snapshot confirms",
  );
  check(
    verifyAddEffectOutcome(
      ok(doc([withSprite("e")]), "1:proof508", "AddComponent"),
      "e",
      "Sprite2D",
      { tint: "red" },
      { snapshot: doc([withSprite("e")]), revision: "1:proof508" },
    ).kind === "no_op",
    "508-add-no-op: component already present + revision unchanged is a legitimate no-op",
  );
}

// ── TASK-729: shared entity-mutation application (GUI + WebMCP) ─────

async function proofSharedEntityMutation729(): Promise<void> {
  const doc = (entities: unknown[]): SceneDocument =>
    ({
      version: "1",
      scene_id: "proof729",
      name: "Proof729",
      entities,
    }) as SceneDocument;
  const ent = (id: string, name: string, extra: object = {}) => ({
    id,
    name,
    components: [] as unknown[],
    ...extra,
  });
  const eqJson = (a: unknown, b: unknown): boolean =>
    JSON.stringify(a) === JSON.stringify(b);
  const okResult = (
    snapshot: SceneDocument,
    revision: string | null,
  ): ControllerDispatchResult => ({
    inverse: { type: "RenameEntity" },
    snapshot,
    revision,
  });

  // Builder parity: the shared builder reproduces BOTH legacy
  // wires byte-for-byte (GUI envelope and WebMCP envelope), with
  // authorship as the only surface parameter.
  check(
    eqJson(
      buildEntityMutationEnvelope(
        { kind: "create", entityId: "e1", name: "N", components: [] },
        { authorship: "agent:webmcp", timestamp: 42 },
      ),
      {
        command: { type: "CreateEntity", id: "e1", name: "N", components: [] },
        metadata: { authorship: "agent:webmcp", timestamp: 42 },
      },
    ),
    "729-build-create: shared envelope equals the legacy WebMCP wire",
  );
  check(
    eqJson(buildEntityMutationCommand({ kind: "delete", entityIds: ["a"] }), {
      type: "DeleteEntity",
      id: "a",
    }),
    "729-build-delete-single: one id keeps the DeleteEntity wire",
  );
  check(
    eqJson(
      buildEntityMutationCommand({ kind: "delete", entityIds: ["a", "b"] }),
      {
        type: "Batch",
        label: "Delete 2 entities",
        commands: [
          { type: "DeleteEntity", id: "a" },
          { type: "DeleteEntity", id: "b" },
        ],
      },
    ),
    "729-build-delete-batch: many ids keep the atomic Batch wire + label",
  );
  check(
    eqJson(
      buildEntityMutationCommand({
        kind: "reparent",
        entityId: "e",
        newParentId: "p1",
        oldParentId: "p0",
      }),
      {
        type: "ReparentEntity",
        entity_id: "e",
        old_parent: "p0",
        new_parent: "p1",
      },
    ),
    "729-build-reparent-gui: GUI wire keeps old_parent pre-state",
  );
  check(
    eqJson(
      buildEntityMutationCommand({
        kind: "reparent",
        entityId: "e",
        newParentId: null,
      }),
      { type: "ReparentEntity", entity_id: "e" },
    ),
    "729-build-reparent-root: root omits new_parent (WebMCP wire, Rust None)",
  );
  check(
    eqJson(
      buildEntityMutationEnvelope(
        {
          kind: "setFieldMultiple",
          entityIds: ["a", "b"],
          typeId: "Transform2D",
          fieldPath: "translation.x",
          value: 9,
        },
        {
          authorship: "user",
          timestamp: 7,
          rationale: "Multi-edit Transform2D.translation.x on 2 entities",
        },
      ),
      {
        command: {
          type: "SetComponentFieldOnMultiple",
          entity_ids: ["a", "b"],
          type_id: "Transform2D",
          field_path: "translation.x",
          value: 9,
        },
        metadata: {
          authorship: "user",
          timestamp: 7,
          rationale: "Multi-edit Transform2D.translation.x on 2 entities",
        },
      },
    ),
    "729-build-set-multiple: GUI rationale rides the shared envelope",
  );

  // Effect verification through the intent dispatch: every kind
  // confirms on its postcondition; the AC2 failure kinds keep
  // their distinct verdicts (unconfirmed / no_op / indeterminate
  // / malformed / error-unavailable / code-less error verbatim).
  const withSprite = (id: string) =>
    ent(id, id, {
      components: [{ type_id: "Sprite2D", values: { tint: "red" } }],
    });
  const withTransform = (id: string, x: number) =>
    ent(id, id, {
      components: [
        { type_id: "Transform2D", values: { translation: { x, y: 0 } } },
      ],
    });
  const confirmedCases: Array<{
    label: string;
    intent: EntityMutationIntent;
    result: ControllerDispatchResult;
  }> = [
    {
      label: "create",
      intent: { kind: "create", entityId: "n", name: "N", components: [] },
      result: okResult(doc([ent("n", "N")]), "2:proof729"),
    },
    {
      label: "rename",
      intent: { kind: "rename", entityId: "e", newName: "After" },
      result: okResult(doc([ent("e", "After")]), "2:proof729"),
    },
    {
      label: "delete-single",
      intent: { kind: "delete", entityIds: ["a"] },
      result: okResult(doc([ent("b", "B")]), "2:proof729"),
    },
    {
      label: "delete-batch",
      intent: { kind: "delete", entityIds: ["a", "b"] },
      result: okResult(doc([ent("c", "C")]), "2:proof729"),
    },
    {
      label: "reparent",
      intent: { kind: "reparent", entityId: "e", newParentId: "p1" },
      result: okResult(doc([ent("e", "E", { parent: "p1" })]), "2:proof729"),
    },
    {
      label: "addComponent",
      intent: {
        kind: "addComponent",
        entityId: "e",
        typeId: "Sprite2D",
        values: { tint: "red" },
      },
      result: okResult(doc([withSprite("e")]), "2:proof729"),
    },
    {
      label: "removeComponent",
      intent: { kind: "removeComponent", entityId: "e", typeId: "Sprite2D" },
      result: okResult(doc([ent("e", "E")]), "2:proof729"),
    },
    {
      label: "setField",
      intent: {
        kind: "setField",
        entityId: "e",
        typeId: "Transform2D",
        fieldPath: "translation.x",
        value: 9,
      },
      result: okResult(doc([withTransform("e", 9)]), "2:proof729"),
    },
    {
      label: "setFieldMultiple",
      intent: {
        kind: "setFieldMultiple",
        entityIds: ["a", "b"],
        typeId: "Transform2D",
        fieldPath: "translation.x",
        value: 9,
      },
      result: okResult(
        doc([withTransform("a", 9), withTransform("b", 9)]),
        "2:proof729",
      ),
    },
  ];
  for (const testCase of confirmedCases) {
    check(
      verifyEntityMutationEffect(testCase.intent, testCase.result).kind ===
        "confirmed",
      `729-verify-${testCase.label}: postcondition in snapshot confirms`,
    );
  }
  const renameIntent: EntityMutationIntent = {
    kind: "rename",
    entityId: "e",
    newName: "After",
  };
  check(
    verifyEntityMutationEffect(
      renameIntent,
      okResult(doc([ent("e", "Before")]), "2:proof729"),
    ).kind === "unconfirmed",
    "729-verify-rename-unconfirmed: old name is sin efecto, never success",
  );
  const namedBefore = {
    snapshot: doc([ent("e", "After")]),
    revision: "1:proof729",
  };
  check(
    verifyEntityMutationEffect(
      renameIntent,
      okResult(doc([ent("e", "After")]), "1:proof729"),
      namedBefore,
    ).kind === "no_op",
    "729-verify-rename-no-op: already named + revision unchanged is no_op",
  );
  check(
    verifyEntityMutationEffect(
      renameIntent,
      okResult(doc([ent("e", "After")]), null),
      namedBefore,
    ).kind === "indeterminate",
    "729-verify-rename-indeterminate: already named + unknown revision",
  );
  check(
    verifyEntityMutationEffect(
      { kind: "delete", entityIds: ["a"] },
      okResult(doc([ent("b", "B")]), "1:proof729"),
      { snapshot: doc([ent("b", "B")]), revision: "1:proof729" },
    ).kind === "no_op",
    "729-verify-delete-no-op: already absent + unchanged revision is no_op",
  );
  check(
    verifyEntityMutationEffect(
      { kind: "create", entityId: "n", name: "N", components: [] },
      okResult(doc([ent("n", "N")]), "2:proof729"),
      { snapshot: doc([ent("n", "N")]), revision: "1:proof729" },
    ).kind === "indeterminate",
    "729-verify-create-indeterminate: id present before dispatch",
  );
  check(
    verifyEntityMutationEffect(renameIntent, {} as ControllerDispatchResult)
      .kind === "malformed",
    "729-verify-malformed: {} cannot confirm anything",
  );
  const unavailable = verifyEntityMutationEffect(renameIntent, {
    error: "wasm export not available",
    code: EXPORT_NOT_AVAILABLE_CODE,
  });
  check(
    unavailable.kind === "error" && unavailable.unavailable,
    "729-verify-unavailable: missing binding stays the capability lane",
  );
  const codeless = verifyEntityMutationEffect(renameIntent, {
    error: "Entity not found: e",
  });
  check(
    codeless.kind === "error" &&
      codeless.cause === "Entity not found: e" &&
      codeless.code === undefined,
    "729-verify-codeless: legacy rejection keeps verbatim cause, no code",
  );
}

async function proofApplyEntityMutation729(): Promise<void> {
  const doc = (entities: unknown[]): SceneDocument =>
    ({
      version: "1",
      scene_id: "proof729",
      name: "Proof729",
      entities,
    }) as SceneDocument;
  const beforeDoc = doc([{ id: "e", name: "Before", components: [] }]);
  const afterDoc = doc([{ id: "e", name: "After", components: [] }]);
  const renameIntent: EntityMutationIntent = {
    kind: "rename",
    entityId: "e",
    newName: "After",
  };
  const agentAuthorship = { authorship: "agent:webmcp", timestamp: 42 };

  function stubGateway(options: {
    observation: SceneObservation;
    dispatchResult: unknown;
    custody?: "pending" | "clear" | "error";
  }): {
    gateway: EntityMutationGatewayLike;
    observeCalls: () => number;
    dispatchCalls: () => number;
    envelopes: unknown[];
  } {
    let observes = 0;
    let dispatches = 0;
    const envelopes: unknown[] = [];
    const gateway: EntityMutationGatewayLike = {
      observeSceneSnapshot: async () => {
        observes += 1;
        return options.observation;
      },
      dispatchCommand: async (envelope: unknown) => {
        dispatches += 1;
        envelopes.push(envelope);
        return options.dispatchResult as never;
      },
    };
    if (options.custody !== undefined) {
      const custodyKind = options.custody;
      gateway.getPendingCustodyStatus = async () =>
        custodyKind === "pending"
          ? {
              ok: true as const,
              value: {
                status: "pending" as const,
                originPath: "/origin.scn",
                sceneId: "proof729",
                revision: 1,
              },
            }
          : custodyKind === "clear"
            ? { ok: true as const, value: { status: "clear" as const } }
            : {
                ok: false as const,
                error: "wasm export not available",
                code: EXPORT_NOT_AVAILABLE_CODE,
              };
    }
    return {
      gateway,
      observeCalls: () => observes,
      dispatchCalls: () => dispatches,
      envelopes,
    };
  }

  // Success: exactly one observation + one dispatch, confirmed
  // against the returned snapshot, agent authorship on the wire.
  const success = stubGateway({
    observation: { status: "ok", snapshot: beforeDoc, revision: "1:proof729" },
    dispatchResult: {
      inverse: { type: "RenameEntity" },
      snapshot: afterDoc,
      revision: "2:proof729",
    },
    custody: "clear",
  });
  const successApp = await applyEntityMutation(
    success.gateway,
    renameIntent,
    agentAuthorship,
  );
  check(
    successApp.status === "completed" &&
      successApp.outcome.kind === "confirmed" &&
      successApp.before.revision === "1:proof729" &&
      success.observeCalls() === 1 &&
      success.dispatchCalls() === 1,
    "729-apply-success: one observe + one dispatch, confirmed with attribution",
  );
  check(
    JSON.stringify(success.envelopes[0]) ===
      JSON.stringify({
        command: { type: "RenameEntity", entity_id: "e", new_name: "After" },
        metadata: { authorship: "agent:webmcp", timestamp: 42 },
      }),
    "729-apply-success: dispatched envelope is the shared wire + agent authorship",
  );

  // Observation failures dispatch NOTHING (one mutation per
  // intention includes zero on an unattributable pre-state).
  for (const [label, observation] of [
    ["unstable", { status: "unstable", attempts: 3 } as SceneObservation],
    [
      "null-snapshot",
      { status: "ok", snapshot: null, revision: "0:" } as SceneObservation,
    ],
    [
      "contended",
      { status: "contended", access: "contended" } as SceneObservation,
    ],
  ] as const) {
    const failing = stubGateway({
      observation,
      dispatchResult: {
        inverse: { type: "RenameEntity" },
        snapshot: afterDoc,
        revision: "2:proof729",
      },
    });
    const failedApp = await applyEntityMutation(
      failing.gateway,
      renameIntent,
      agentAuthorship,
    );
    check(
      failedApp.status === "observation_failed" &&
        failing.dispatchCalls() === 0,
      `729-apply-observation-${label}: nothing dispatched without a coherent before`,
    );
  }

  // Known pending custody blocks BEFORE dispatch; an unreadable
  // probe keeps the legacy unguarded lane and proceeds.
  const blocked = stubGateway({
    observation: { status: "ok", snapshot: beforeDoc, revision: "1:proof729" },
    dispatchResult: {
      inverse: { type: "RenameEntity" },
      snapshot: afterDoc,
      revision: "2:proof729",
    },
    custody: "pending",
  });
  const blockedApp = await applyEntityMutation(
    blocked.gateway,
    renameIntent,
    agentAuthorship,
  );
  check(
    blockedApp.status === "custody_pending" &&
      blockedApp.code === "custody_pending" &&
      blocked.dispatchCalls() === 0 &&
      blocked.observeCalls() === 0,
    "729-apply-custody: known pending custody blocks before observe/dispatch",
  );
  const unguarded = stubGateway({
    observation: { status: "ok", snapshot: beforeDoc, revision: "1:proof729" },
    dispatchResult: {
      inverse: { type: "RenameEntity" },
      snapshot: afterDoc,
      revision: "2:proof729",
    },
    custody: "error",
  });
  const unguardedApp = await applyEntityMutation(
    unguarded.gateway,
    renameIntent,
    agentAuthorship,
  );
  check(
    unguardedApp.status === "completed" &&
      unguardedApp.outcome.kind === "confirmed" &&
      unguarded.dispatchCalls() === 1,
    "729-apply-custody-error: unreadable probe keeps the legacy lane",
  );

  // Malformed and code-less rejection verdicts ride the completed
  // lane verbatim (adapter maps them to its typed codes).
  const malformed = stubGateway({
    observation: { status: "ok", snapshot: beforeDoc, revision: "1:proof729" },
    dispatchResult: {},
  });
  const malformedApp = await applyEntityMutation(
    malformed.gateway,
    renameIntent,
    agentAuthorship,
  );
  check(
    malformedApp.status === "completed" &&
      malformedApp.outcome.kind === "malformed" &&
      malformed.dispatchCalls() === 1,
    "729-apply-malformed: {} result is malformed, dispatched exactly once",
  );
  const rejected = stubGateway({
    observation: { status: "ok", snapshot: beforeDoc, revision: "1:proof729" },
    dispatchResult: { error: "Entity not found: e" },
  });
  const rejectedApp = await applyEntityMutation(
    rejected.gateway,
    renameIntent,
    agentAuthorship,
  );
  check(
    rejectedApp.status === "completed" &&
      rejectedApp.outcome.kind === "error" &&
      rejectedApp.outcome.cause === "Entity not found: e" &&
      rejectedApp.outcome.code === undefined,
    "729-apply-rejected: code-less rejection keeps verbatim cause for legacy mapping",
  );
}

async function proofControllerEntityMutation729(): Promise<void> {
  const beforeDoc: SceneDocument = {
    version: "1",
    scene_id: "proof729",
    name: "Proof729",
    entities: [{ id: "e", name: "Before", components: [] }],
  } as SceneDocument;
  const afterDoc: SceneDocument = {
    version: "1",
    scene_id: "proof729",
    name: "Proof729",
    entities: [{ id: "e", name: "After", components: [] }],
  } as SceneDocument;
  const renameIntent: EntityMutationIntent = {
    kind: "rename",
    entityId: "e",
    newName: "After",
  };

  // GUI lane: the controller lane publishes the dispatch snapshot
  // (as `dispatch()` always has) AND returns the shared verified
  // application with the coherent before evidence attached.
  const laneEnvelopes: unknown[] = [];
  const laneGateway = {
    observeSceneSnapshot: async () => ({
      status: "ok" as const,
      snapshot: beforeDoc,
      revision: "1:proof729",
    }),
    getPendingCustodyStatus: async () => ({
      ok: true as const,
      value: { status: "clear" as const },
    }),
    getSceneRevision: async () => "2:proof729",
    dispatchCommand: async (envelope: unknown) => {
      laneEnvelopes.push(envelope);
      return {
        inverse: { type: "RenameEntity" },
        snapshot: afterDoc,
        revision: "2:proof729",
      };
    },
  } as unknown as EditorGateway;
  const laneHarness = harness(laneGateway);
  await laneHarness.controller.fetchSnapshot();
  const laneApp = await laneHarness.controller.dispatchEntityMutation(
    renameIntent,
    { authorship: "user", timestamp: 99 },
  );
  check(
    laneApp.status === "completed" &&
      laneApp.outcome.kind === "confirmed" &&
      laneApp.before.revision === "1:proof729",
    "729-controller-success: confirmed with coherent before attribution",
  );
  check(
    laneHarness.published.length === 2 &&
      laneHarness.published[1].entities[0]?.name === "After" &&
      laneHarness.controller.getLastRevision() === "2:proof729",
    "729-controller-success: dispatch snapshot published at its own revision",
  );
  check(
    JSON.stringify(laneEnvelopes[0]) ===
      JSON.stringify({
        command: { type: "RenameEntity", entity_id: "e", new_name: "After" },
        metadata: { authorship: "user", timestamp: 99 },
      }) && laneEnvelopes.length === 1,
    "729-controller-success: exactly one dispatch, user authorship on the wire",
  );

  // GUI lane, unstable observation: nothing dispatched, nothing
  // published beyond the initial fetch.
  let unstableDispatches = 0;
  const unstableGateway = {
    observeSceneSnapshot: async () => ({
      status: "unstable" as const,
      attempts: 3,
    }),
    getPendingCustodyStatus: async () => ({
      ok: true as const,
      value: { status: "clear" as const },
    }),
    getSceneRevision: async () => "1:proof729",
    dispatchCommand: async () => {
      unstableDispatches += 1;
      return {
        inverse: { type: "RenameEntity" },
        snapshot: afterDoc,
        revision: "2:proof729",
      };
    },
  } as unknown as EditorGateway;
  const unstableHarness = harness(unstableGateway);
  const unstableApp = await unstableHarness.controller.dispatchEntityMutation(
    renameIntent,
    {
      authorship: "user",
      timestamp: 100,
    },
  );
  check(
    unstableApp.status === "observation_failed" &&
      unstableDispatches === 0 &&
      unstableHarness.published.length === 0,
    "729-controller-unstable: observation failure dispatches and publishes nothing",
  );

  // GUI lane, known pending custody: the dispatch core blocks
  // before the bridge; the application verdict is the typed
  // custody error and the gateway dispatch never runs.
  let custodyDispatches = 0;
  const custodyGateway = {
    observeSceneSnapshot: async () => ({
      status: "ok" as const,
      snapshot: beforeDoc,
      revision: "1:proof729",
    }),
    getPendingCustodyStatus: async () => ({
      ok: true as const,
      value: {
        status: "pending" as const,
        originPath: "/origin.scn",
        sceneId: "proof729",
        revision: 1,
      },
    }),
    getSceneRevision: async () => "1:proof729",
    dispatchCommand: async () => {
      custodyDispatches += 1;
      return {
        inverse: { type: "RenameEntity" },
        snapshot: afterDoc,
        revision: "2:proof729",
      };
    },
  } as unknown as EditorGateway;
  const custodyHarness = harness(custodyGateway);
  const custodyApp = await custodyHarness.controller.dispatchEntityMutation(
    renameIntent,
    { authorship: "user", timestamp: 101 },
  );
  check(
    custodyApp.status === "completed" &&
      custodyApp.outcome.kind === "error" &&
      custodyApp.outcome.code === "custody_pending" &&
      custodyDispatches === 0,
    "729-controller-custody: pending custody blocks before the bridge dispatch",
  );
}

// ── TASK-482: session recovery with the SAME token ───────────────────

async function proofSessionRecoverySameToken482(): Promise<void> {
  // TASK-462 retained the last known pair under `contended`, but
  // `checkRevision` only refetched when the scalar token MOVED —
  // a session that heals with no mutation returns the SAME token,
  // so the busy warning stuck forever (the R10-B probe). The fix
  // refetches while a surfaced error is outstanding; the healthy
  // path (no error, token equal) must stay scalar-only.
  function docFor(counter: number): SceneDocument {
    return {
      version: "0.1",
      scene_id: "proof-scene",
      name: "proof-scene",
      entities: [{ id: "doc", name: `rev-${counter}`, components: [] }],
    };
  }
  function makeSessionStub() {
    const state = {
      mode: "ok" as "ok" | "busy" | "absent" | "empty" | "stale-ok",
      reads: 0,
      scalarReads: 0,
    };
    const gateway = {
      getSceneRevision: async () => {
        state.scalarReads += 1;
        return state.mode === "busy" ||
          state.mode === "absent" ||
          state.mode === "empty"
          ? "0:"
          : "1:proof-scene";
      },
      observeSceneSnapshot: async () => {
        state.reads += 1;
        if (state.mode === "busy") {
          return { status: "contended" as const, access: "contended" as const };
        }
        if (state.mode === "absent") {
          return { status: "contended" as const, access: "absent" as const };
        }
        if (state.mode === "empty") {
          return { status: "ok" as const, snapshot: null, revision: "0:" };
        }
        if (state.mode === "stale-ok") {
          return {
            status: "ok" as const,
            snapshot: docFor(0),
            revision: "0:proof-scene",
          };
        }
        return {
          status: "ok" as const,
          snapshot: docFor(1),
          revision: "1:proof-scene",
        };
      },
      dispatchCommand: async () => ({}),
    } as unknown as EditorGateway;
    return { state, gateway };
  }

  // AC1+AC3: contended retains + warns once; same-token recovery
  // refetches exactly once, clears, republishes; healthy checks
  // between those points never read a full observation.
  const a = makeSessionStub();
  const ha = harness(a.gateway);
  await ha.controller.fetchSnapshot();
  check(ha.published.length === 1, "482-valid: document published");
  checkCoherentPair(ha, "482-valid");
  check(
    a.state.reads === 1 && ha.errors.length === 0,
    "482-valid: one observation, no error",
  );

  await ha.controller.checkRevision();
  check(
    a.state.scalarReads === 1 &&
      a.state.reads === 1 &&
      ha.published.length === 1 &&
      ha.errors.length === 0,
    "482-healthy: unchanged token stays scalar-only (no observation, no clone)",
  );

  a.state.mode = "busy";
  await ha.controller.checkRevision();
  await ha.controller.checkRevision();
  check(
    ha.published.length === 1 &&
      ha.controller.getLastRevision() === "1:proof-scene",
    "482-contended: last known pair retained, nothing published",
  );
  check(
    ha.errors.filter((e) => e !== null).length === 1 &&
      (ha.errors[ha.errors.length - 1] ?? "").includes("busy"),
    "482-contended: busy warning surfaced exactly once across polls",
  );

  // Recovery WITHOUT mutation: the scalar token is unchanged.
  a.state.mode = "ok";
  const readsBeforeRecovery = a.state.reads;
  await ha.controller.checkRevision();
  check(
    a.state.reads === readsBeforeRecovery + 1,
    "482-recovery: same token refetched exactly one full observation",
  );
  check(
    ha.errors[ha.errors.length - 1] === null &&
      ha.errors.filter((e) => e !== null).length === 1,
    "482-recovery: warning cleared exactly once on same-token recovery",
  );
  check(ha.published.length === 2, "482-recovery: pair republished");
  checkCoherentPair(ha, "482-recovery");

  const readsAfterRecovery = a.state.reads;
  const errorsAfterRecovery = ha.errors.length;
  await ha.controller.checkRevision();
  check(
    a.state.reads === readsAfterRecovery &&
      ha.published.length === 2 &&
      ha.errors.length === errorsAfterRecovery,
    "482-healthy-after: back to scalar-only, no duplicate publish or error",
  );

  // AC2: a persistent error keeps the data with explicit state;
  // the same cause dedupes, a changed cause surfaces once more.
  a.state.mode = "busy";
  await ha.controller.checkRevision();
  await ha.controller.checkRevision();
  check(
    ha.published.length === 2 &&
      ha.controller.getLastRevision() === "1:proof-scene" &&
      ha.errors.filter((e) => e !== null).length === 2 &&
      (ha.errors[ha.errors.length - 1] ?? "").includes("busy"),
    "482-persistent: data retained, new episode surfaced once and deduped",
  );
  a.state.mode = "absent";
  await ha.controller.checkRevision();
  await ha.controller.checkRevision();
  check(
    ha.published.length === 2 &&
      ha.errors.filter((e) => e !== null).length === 3 &&
      (ha.errors[ha.errors.length - 1] ?? "").includes("no editor session"),
    "482-absent: changed cause surfaced once, still deduped, data retained",
  );

  // AC2: a stale (observation, token) pair arriving during the
  // recovery attempt regresses nothing and clears nothing; the
  // first CURRENT pair is the one that clears the warning.
  a.state.mode = "stale-ok";
  await ha.controller.checkRevision();
  check(
    ha.published.length === 2 &&
      ha.controller.getLastRevision() === "1:proof-scene" &&
      (ha.errors[ha.errors.length - 1] ?? "").includes("no editor session"),
    "482-stale: outdated pair rejected, warning and pair intact",
  );
  a.state.mode = "ok";
  await ha.controller.checkRevision();
  check(
    ha.published.length === 3 && ha.errors[ha.errors.length - 1] === null,
    "482-stale-recovery: current pair publishes and clears",
  );
  checkCoherentPair(ha, "482-stale-recovery");
  checkPublishSequenceMonotonic(ha, "482");

  // AC2: the legitimate empty pair is valid state, not an error —
  // it publishes (null document, "0:"), clears a prior warning,
  // and does not retrigger fetches while it stays current.
  const b = makeSessionStub();
  const scenes: (SceneDocument | null)[] = [];
  const errorsB: (string | null)[] = [];
  const controllerB = new SceneStateController(b.gateway, {
    onScene: (document) => scenes.push(document),
    onError: (message) => errorsB.push(message),
  });
  await controllerB.fetchSnapshot();
  b.state.mode = "busy";
  await controllerB.checkRevision();
  check(
    scenes.length === 1 &&
      controllerB.getLastRevision() === "1:proof-scene" &&
      errorsB.filter((e) => e !== null).length === 1,
    "482-empty-contended: document retained with one busy warning",
  );
  b.state.mode = "empty";
  await controllerB.checkRevision();
  check(
    scenes.length === 2 &&
      scenes[1] === null &&
      controllerB.getLastRevision() === "0:" &&
      errorsB[errorsB.length - 1] === null &&
      errorsB.filter((e) => e !== null).length === 1,
    "482-empty: genuine empty pair published and warning cleared",
  );
  const readsWhileEmpty = b.state.reads;
  await controllerB.checkRevision();
  check(
    b.state.reads === readsWhileEmpty && scenes.length === 2,
    "482-empty-healthy: current empty pair needs no refetch",
  );
}

// ── TASK-496: selection intent across an async mutation flight ───────

async function proofSelectionIntent496(): Promise<void> {
  const intent = (
    documentId: string | null,
    ids: string[],
  ): SelectionIntentSnapshot => captureSelectionIntent(documentId, ids);

  // Intent identity: document + selected-id SET (order-free).
  check(
    !selectionIntentChanged(
      intent("doc", ["a", "b"]),
      intent("doc", ["b", "a"]),
    ),
    "496-intent-order: same set in another order is the same intent",
  );
  check(
    selectionIntentChanged(intent("doc", ["a"]), intent("doc", ["b"])),
    "496-intent-selection: a different selection is a moved intent",
  );
  check(
    selectionIntentChanged(intent("doc", ["a"]), intent("doc", [])),
    "496-intent-cleared: clearing the selection moves the intent",
  );
  check(
    selectionIntentChanged(intent("doc1", ["a"]), intent("doc2", ["a"])),
    "496-intent-document: same ids in another document is a moved intent",
  );
  check(
    selectionIntentChanged(intent("doc", ["a"]), intent("doc", ["a", "b"])),
    "496-intent-added: adding to a multi-selection moves the intent",
  );

  // The snapshot copies: mutating the source set during the flight
  // must not leak into the intent captured at dispatch time.
  const source = new Set(["a"]);
  const captured = captureSelectionIntent("doc", source);
  source.add("b");
  check(
    captured.selectedIds.length === 1 && captured.selectedIds[0] === "a",
    "496-capture-copies: later source mutations do not reach the snapshot",
  );

  // Create completion: the created entity takes selection + focus
  // only when the intent is untouched since dispatch.
  check(
    createdEntityTakesSelection(intent("doc", ["a"]), intent("doc", ["a"])),
    "496-create-untouched: no interference keeps the TASK-472 success path",
  );
  check(
    !createdEntityTakesSelection(intent("doc", ["a"]), intent("doc", ["b"])),
    "496-create-moved: selecting B during the flight is not robbed",
  );
  check(
    !createdEntityTakesSelection(intent("doc", ["a"]), intent("doc", [])),
    "496-create-cleared: clearing during the flight is not overridden",
  );
  check(
    !createdEntityTakesSelection(intent("doc1", ["a"]), intent("doc2", ["a"])),
    "496-create-document: a document switch during the flight wins",
  );
  check(
    createdEntityTakesSelection(intent("doc", ["a"]), intent("doc", ["a"])),
    "496-create-net-same: select-away-and-back nets to the same intent",
  );

  // Delete completion: semantic removal of verified-deleted ids
  // from the selection current at completion; null = write nothing.
  const afterUntouched = selectionAfterVerifiedDelete(
    intent("doc", ["a"]),
    intent("doc", ["a"]),
    ["a"],
  );
  check(
    afterUntouched !== null && afterUntouched.length === 0,
    "496-delete-untouched: deleting the selection clears it (TASK-472 path)",
  );
  check(
    selectionAfterVerifiedDelete(intent("doc", ["a"]), intent("doc", ["b"]), [
      "a",
    ]) === null,
    "496-delete-moved: B selected during the flight survives untouched",
  );
  const afterPartial = selectionAfterVerifiedDelete(
    intent("doc", ["a", "b"]),
    intent("doc", ["a", "b"]),
    ["a"],
  );
  check(
    afterPartial !== null &&
      afterPartial.length === 1 &&
      afterPartial[0] === "b",
    "496-delete-semantic: multi-selection loses only the deleted id",
  );
  const afterBatch = selectionAfterVerifiedDelete(
    intent("doc", ["a", "b"]),
    intent("doc", ["a", "b", "c"]),
    ["a", "b"],
  );
  check(
    afterBatch !== null && afterBatch.length === 1 && afterBatch[0] === "c",
    "496-delete-batch: ids selected during the flight survive a batch delete",
  );
  check(
    selectionAfterVerifiedDelete(
      intent("doc1", ["a"]),
      intent("doc2", ["a", "b"]),
      ["a"],
    ) === null,
    "496-delete-document: a document switch during the flight writes nothing",
  );
  check(
    selectionAfterVerifiedDelete(intent("doc", ["a"]), intent("doc", []), [
      "a",
    ]) === null,
    "496-delete-already-clear: an already-empty selection needs no write",
  );

  // Deferred-promise flights: intent captured at dispatch, the
  // completion parked on a gate, the user moves meanwhile, and the
  // decision reads the intent current at release — the exact
  // ordering the React handler hits across its await.
  async function flight<T>(
    mutate: (setCurrent: (doc: string | null, ids: string[]) => void) => void,
    decide: (
      before: SelectionIntentSnapshot,
      after: SelectionIntentSnapshot,
    ) => T,
  ): Promise<T> {
    let current = intent("doc", ["a"]);
    const before = captureSelectionIntent(
      current.documentId,
      current.selectedIds,
    );
    let release: () => void = () => undefined;
    const gate = new Promise<void>((resolveGate) => {
      release = resolveGate;
    });
    const completion = gate.then(() =>
      decide(
        before,
        captureSelectionIntent(current.documentId, current.selectedIds),
      ),
    );
    mutate((doc, ids) => {
      current = intent(doc, ids);
    });
    release();
    return completion;
  }

  check(
    await flight(
      () => undefined,
      (before, after) => createdEntityTakesSelection(before, after),
    ),
    "496-flight-create-idle: untouched flight still selects on completion",
  );
  check(
    !(await flight(
      (setCurrent) => setCurrent("doc", ["b"]),
      (before, after) => createdEntityTakesSelection(before, after),
    )),
    "496-flight-create-moved: selection moved during the flight keeps B",
  );
  check(
    !(await flight(
      (setCurrent) => setCurrent("doc2", ["b"]),
      (before, after) => createdEntityTakesSelection(before, after),
    )),
    "496-flight-create-document: document switched during the flight keeps the new intent",
  );
  check(
    (await flight(
      (setCurrent) => setCurrent("doc", ["b"]),
      (before, after) => selectionAfterVerifiedDelete(before, after, ["a"]),
    )) === null,
    "496-flight-delete-moved: B selected during the delete flight is preserved",
  );
  const flightDeleteIdle = await flight(
    () => undefined,
    (before, after) => selectionAfterVerifiedDelete(before, after, ["a"]),
  );
  check(
    flightDeleteIdle !== null && flightDeleteIdle.length === 0,
    "496-flight-delete-idle: untouched delete flight still clears on completion",
  );
  check(
    (await flight(
      (setCurrent) => setCurrent("doc2", ["x"]),
      (before, after) => selectionAfterVerifiedDelete(before, after, ["a"]),
    )) === null,
    "496-flight-delete-document: document switched during the delete flight writes nothing",
  );
}

// ── TASK-512: intent generations + history/return semantics ─────────
//
// Policy under proof (AC2): the production handler stamps every
// snapshot with EVENT generations. Selecting away and back (ABA)
// during a flight is a MOVED intent; focus-only (no selection-set
// change, no generation bump) is not. A document round-trip
// A→B→A reuses the id string but not the generation. Snapshots
// without generations keep the TASK-496 value fallback above
// (496-create-net-same), which is exactly why that check carries
// no generations.

async function proofSelectionIntent512(): Promise<void> {
  const gen = (
    documentId: string | null,
    ids: string[],
    documentGeneration = 0,
    selectionGeneration = 0,
  ): SelectionIntentSnapshot =>
    captureSelectionIntent(documentId, ids, {
      documentGeneration,
      selectionGeneration,
    });

  // Event intent: ABA with bumped selection generation moved.
  check(
    selectionIntentChanged(gen("doc", ["a"], 0, 0), gen("doc", ["a"], 0, 2)),
    "512-aba-moved: select-away-and-back bumps the selection generation",
  );
  check(
    !selectionIntentChanged(gen("doc", ["a"], 0, 0), gen("doc", ["a"], 0, 0)),
    "512-focus-only: no selection event and same set is not a move",
  );
  check(
    !createdEntityTakesSelection(
      gen("doc", ["a"], 0, 0),
      gen("doc", ["a"], 0, 2),
    ),
    "512-create-aba: ABA flight does not lose selection/focus to the new entity",
  );
  check(
    selectionAfterVerifiedDelete(
      gen("doc1", ["a"], 0, 0),
      gen("doc1", ["a"], 1, 0),
      ["a"],
    ) === null,
    "512-delete-reinstantiated: same id, new document generation writes nothing",
  );

  // Document identity: generation distinguishes same-id instances.
  check(
    selectionIntentChanged(gen("doc", ["a"], 0, 0), gen("doc", ["a"], 1, 0)),
    "512-docgen-return: A->B->A same id but new generation is a changed intent",
  );
  check(
    !selectionSetMoved(gen("doc", ["a"], 0, 0), gen("doc", ["a"], 1, 0)),
    "512-setmoved-docgen-ignored: a pure document bump is not a selection move",
  );
  check(
    selectionSetMoved(gen("doc", ["a"], 0, 0), gen("doc", ["b"], 1, 1)),
    "512-setmoved-selection: a selection event during a reload counts",
  );
  check(
    !selectionSetMoved(gen("doc", ["a"], 0, 0), gen("doc", ["a"], 0, 0)),
    "512-setmoved-idle: untouched selection does not move",
  );

  // History completion: semantic against the CURRENT selection.
  const untouchedUndo = selectionAfterHistory(
    gen("doc", ["x"], 0, 0),
    gen("doc", ["x"], 0, 0),
    ["a", "b", "c"],
  );
  check(
    untouchedUndo !== null && untouchedUndo.length === 0,
    "512-history-untouched: undoing the selected creation clears (TASK-363 path)",
  );
  check(
    selectionAfterHistory(gen("doc", ["x"], 0, 0), gen("doc", ["b"], 0, 1), [
      "a",
      "b",
      "c",
    ]) === null,
    "512-history-moved: B selected during the undo flight survives untouched",
  );
  const movedToRemoved = selectionAfterHistory(
    gen("doc", ["a"], 0, 0),
    gen("doc", ["x"], 0, 1),
    ["a", "b"],
  );
  check(
    movedToRemoved !== null && movedToRemoved.length === 0,
    "512-history-moved-removed: only ids the operation removed leave the current selection",
  );
  const partial = selectionAfterHistory(
    gen("doc", ["x", "b"], 0, 0),
    gen("doc", ["x", "b", "c"], 0, 1),
    ["b", "c"],
  );
  check(
    partial !== null &&
      partial.length === 2 &&
      partial.includes("b") &&
      partial.includes("c"),
    "512-history-partial: multi-selection loses only the removed id",
  );
  check(
    selectionAfterHistory(gen("doc", ["x"], 0, 0), gen("doc", ["c"], 0, 1), [
      "a",
      "b",
      "c",
      "x",
    ]) === null,
    "512-history-redo-restored: redo never auto-selects the restored entity over C",
  );
  check(
    selectionAfterHistory(gen("doc1", ["x"], 0, 0), gen("doc2", ["x"], 0, 0), [
      "a",
    ]) === null,
    "512-history-document: a document switch during the flight writes nothing",
  );
  check(
    selectionAfterHistory(gen("doc", ["x"], 0, 0), gen("doc", ["x"], 1, 0), [
      "a",
    ]) === null,
    "512-history-return: tab round-trip A->B->A during the flight writes nothing",
  );
  check(
    selectionAfterHistory(
      gen("doc", ["x"], 0, 0),
      gen("doc", ["b"], 0, 1),
      null,
    ) === null,
    "512-history-unverified: unparseable snapshot writes no selection",
  );
  check(
    selectionAfterHistory(gen("doc", [], 0, 0), gen("doc", [], 0, 0), [
      "a",
      "b",
    ]) === null,
    "512-history-empty: empty current selection needs no write",
  );

  // Deferred flight with generations, the exact handler ordering:
  // capture at dispatch, parked gate, user moves (ABA), release.
  async function gFlight<T>(
    mutate: (
      setCurrent: (docGen: number, selGen: number, ids: string[]) => void,
    ) => void,
    decide: (
      before: SelectionIntentSnapshot,
      after: SelectionIntentSnapshot,
    ) => T,
  ): Promise<T> {
    let current = gen("doc", ["a"], 0, 0);
    const before = gen("doc", current.selectedIds, 0, 0);
    let release: () => void = () => undefined;
    const gate = new Promise<void>((resolveGate) => {
      release = resolveGate;
    });
    const completion = gate.then(() => decide(before, current));
    mutate((docGen, selGen, ids) => {
      current = gen("doc", ids, docGen, selGen);
    });
    release();
    return completion;
  }
  check(
    !(await gFlight(
      (set) => {
        set(0, 1, ["b"]);
        set(0, 2, ["a"]);
      },
      (before, after) => createdEntityTakesSelection(before, after),
    )),
    "512-flight-create-aba: deliberate ABA during the flight keeps A selected",
  );
  check(
    (await gFlight(
      (set) => set(2, 0, ["a"]),
      (before, after) => selectionAfterHistory(before, after, ["a", "b"]),
    )) === null,
    "512-flight-history-roundtrip: document generation moved during the flight, no write",
  );
}

// ── TASK-505: pending-custody recovery + preview refresh ─────────────

async function proofCustodyPending505(): Promise<void> {
  // Gateway decode: clear / pending typed / absent export / malformed.
  {
    const clearBridge = new ControlledBridge();
    clearBridge.custodyAvailable = true;
    const gwClear = createEditorGateway(clearBridge.asBridge());
    const clear = await gwClear.getPendingCustodyStatus();
    check(
      clear.ok && clear.value.status === "clear",
      "505-gateway: clear status",
    );

    const pendingBridge = new ControlledBridge();
    pendingBridge.custodyAvailable = true;
    pendingBridge.custodyPending = true;
    const gwPending = createEditorGateway(pendingBridge.asBridge());
    const pending = await gwPending.getPendingCustodyStatus();
    check(
      pending.ok &&
        pending.value.status === "pending" &&
        pending.value.originPath === "proof-scene" &&
        pending.value.sceneId === "proof-scene" &&
        pending.value.revision === 7,
      "505-gateway: pending status carries origin identity",
    );

    const absent = await createEditorGateway({}).getPendingCustodyStatus();
    check(
      !absent.ok && absent.code === EXPORT_NOT_AVAILABLE_CODE,
      "505-gateway: absent export is export_not_available, never a fabricated clear",
    );

    const malformedBridge = new ControlledBridge();
    malformedBridge.custodyAvailable = true;
    malformedBridge.hooks.custodyStatusEnvelope = () =>
      JSON.stringify({ custody: "bogus" });
    const malformed = await createEditorGateway(
      malformedBridge.asBridge(),
    ).getPendingCustodyStatus();
    check(
      !malformed.ok,
      "505-gateway: malformed status answer is an explicit error",
    );

    const noRestore = await createEditorGateway({}).restorePendingCustody();
    check(
      noRestore.custody === "failed" &&
        noRestore.code === EXPORT_NOT_AVAILABLE_CODE,
      "505-gateway: absent restore export fails typed",
    );
  }

  // Controller: known pending custody blocks edits ONLY while pending;
  // restore lands without repeating the command and republishes the
  // restored document; a second restore is clear and publishes nothing.
  {
    const bridge = new ControlledBridge();
    bridge.custodyAvailable = true;
    const gw = createEditorGateway(bridge.asBridge());
    const h = harness(gw);
    bridge.emitSceneChanged = () => h.controller.onSceneChangedEvent();
    h.controller.mount();
    await h.controller.fetchSnapshot();
    check(
      docTag(h.published[h.published.length - 1]) === 1,
      "505: initial publish rev-1",
    );

    bridge.custodyPending = true;
    const synced = await h.controller.syncCustodyStatus();
    check(
      synced.status === "pending" && h.controller.isCustodyPending(),
      "505: pending custody observable by the controller",
    );
    check(
      h.custodyStates.length === 1 && h.custodyStates[0].status === "pending",
      "505: onCustody fired once for the pending transition",
    );

    const blocked = await h.controller.dispatch({ command: "x" });
    check(
      blocked.code === CUSTODY_PENDING_CODE &&
        (blocked.error ?? "").includes("command did not run"),
      "505: dispatch refused as custody_pending before running",
    );
    check(
      bridge.calls.dispatch === 0,
      "505: blocked command never reached the bridge",
    );

    const restored = await h.controller.restorePendingCustody();
    check(restored.custody === "restored", "505: explicit restore lands");
    check(
      bridge.calls.custodyRestore === 1,
      "505: restore called exactly once",
    );
    check(
      bridge.calls.dispatch === 0,
      "505: restore never repeats the command",
    );
    check(!h.controller.isCustodyPending(), "505: custody clear after landing");
    check(
      docTag(h.published[h.published.length - 1]) === 2 &&
        h.controller.getLastRevision() === "2:proof-scene",
      "505: published document is the RESTORED one (rev-2), not the pre-custody one",
    );
    check(
      h.custodyStates.length === 2 && h.custodyStates[1].status === "clear",
      "505: onCustody fired for the clear transition",
    );

    const publishedCount = h.published.length;
    const again = await h.controller.restorePendingCustody();
    check(again.custody === "clear", "505: second restore reports clear");
    check(
      h.published.length === publishedCount,
      "505: clear restore publishes nothing new",
    );

    // Editing unblocked once custody resolved.
    const after = await h.controller.dispatch({ command: "y" });
    check(
      after.error === undefined && bridge.calls.dispatch === 1,
      "505: dispatch flows after restore",
    );
  }

  // Failed restore: custody (origin) retained, cause surfaced once,
  // nothing publishes; retrying the RESTORE (never the command) lands.
  {
    const bridge = new ControlledBridge();
    bridge.custodyAvailable = true;
    bridge.custodyPending = true;
    bridge.hooks.failCustodyRestore = true;
    const gw = createEditorGateway(bridge.asBridge());
    const h = harness(gw);
    h.controller.mount();
    await h.controller.fetchSnapshot();
    await h.controller.syncCustodyStatus();
    check(h.controller.isCustodyPending(), "505-fail: pending before restore");

    const publishedCount = h.published.length;
    const failed = await h.controller.restorePendingCustody();
    check(
      failed.custody === "failed" &&
        (failed.error ?? "").includes("custody retained"),
      "505-fail: refused restore reports retained custody",
    );
    const kept = h.controller.getCustodyStatus();
    check(
      kept.status === "pending" &&
        kept.originPath === "proof-scene" &&
        kept.revision === 7,
      "505-fail: origin/history identity preserved after failed restore",
    );
    check(
      h.published.length === publishedCount,
      "505-fail: failed restore publishes nothing",
    );
    check(
      h.errors.filter((e) => e !== null).length === 1,
      "505-fail: cause surfaced exactly once",
    );

    bridge.hooks.failCustodyRestore = false;
    const retried = await h.controller.restorePendingCustody();
    check(retried.custody === "restored", "505-fail: retried restore lands");
    check(bridge.calls.dispatch === 0, "505-fail: command never repeated");
    check(
      docTag(h.published[h.published.length - 1]) === 2,
      "505-fail: restored document published after retry",
    );
  }

  // Origin is another scene: restore lands in its slot; the focused
  // view (proof-scene) is preserved, never replaced by the origin doc.
  {
    const bridge = new ControlledBridge();
    bridge.custodyAvailable = true;
    bridge.custodyPending = true;
    bridge.custodyOriginPath = "other-scene";
    bridge.custodySceneId = "other-scene";
    bridge.hooks.custodyRestoreMutatesFocused = false;
    const gw = createEditorGateway(bridge.asBridge());
    const h = harness(gw);
    h.controller.mount();
    await h.controller.fetchSnapshot();
    const outcome = await h.controller.restorePendingCustody();
    check(
      outcome.custody === "restored",
      "505-other: restore lands in origin slot",
    );
    check(!h.controller.isCustodyPending(), "505-other: custody cleared");
    check(
      docTag(h.published[h.published.length - 1]) === 1 &&
        h.published[h.published.length - 1].scene_id === "proof-scene",
      "505-other: focused scene view preserved (origin not focused)",
    );
  }

  // Legacy bridge without custody exports: dispatch lane unchanged.
  {
    const bridge = new ControlledBridge();
    const gw = createEditorGateway(bridge.asBridge());
    const h = harness(gw);
    h.controller.mount();
    await h.controller.fetchSnapshot();
    const result = await h.controller.dispatch({ command: "legacy" });
    check(
      result.error === undefined && bridge.calls.dispatch === 1,
      "505-legacy: bridge without custody export dispatches as before",
    );
    check(
      !h.controller.isCustodyPending(),
      "505-legacy: no fabricated pending state",
    );
  }
}

// ── run ────────────────────────────────────────────────────────────────

async function main(): Promise<void> {
  await proofObservationBracket();
  await proofCoherentObservation();
  await proofControllerPublish();
  await proofOutOfOrderGuard();
  await proofDispatchSync();
  await proofDispatchAsyncFallback();
  await proofDispatchSerialization();
  await proofUnmount();
  await proofUnavailablePolling();
  await proofSessionAccess462();
  await proofSessionRecoverySameToken482();
  await proofAddComponentVerification();
  await proofEntityMutationVerification472();
  await proofDispatchEffect508();
  await proofSharedEntityMutation729();
  await proofApplyEntityMutation729();
  await proofControllerEntityMutation729();
  await proofSelectionIntent496();
  await proofSelectionIntent512();
  await proofCustodyPending505();
  __resetEditorGatewayForTests();
  console.log(`SCENE-OBSERVATION NODE PROOF: PASS (${assertions} assertions)`);
}

main().catch((error: unknown) => {
  console.error(error);
  process.exit(1);
});
