/**
 * Headless node proof for the shared diagnostics observation (TASK-721).
 * Bundled and run by the shared TASK-403 Node runner
 * (`node tools/pipeline-inventory/node-proofs.mjs --profile quick`).
 *
 * What is real: the framework-free `DiagnosticsObservationStore` (the
 * exact controller the module singleton wires to the gateway) and the
 * pure `spriteIssuesResultFromObservations` mapping consumed by
 * `useProblems`. What is simulated: the bridge getters, scene revision
 * token, connection epoch, DOM scene-changed event and timers/clock —
 * deterministic fakes so mount/unmount, single-flight, invalidation,
 * failure and the AC3 fixed-scenario measurement are reproducible.
 *
 * Matrix (AC1/AC2):
 * - single-flight/shared reads: N subscribers (and the three
 *   capabilities in one mount wave) issue one bridge read per capability;
 *   every subscriber reads the same snapshot identity;
 * - event invalidation: `bevy-scene-changed` drops the cache, keeps the
 *   previous observation until the new read lands, coalesces events
 *   arriving mid-flight into one follow-up read, and never publishes a
 *   superseded response;
 * - revision invalidation: a changed scene revision invalidates the cache
 *   (same-revision remount reuses it without getter calls; changed-revision
 *   remount and fallback detect it and refetch, even to a valid empty list);
 * - session epoch change resets the session cache (old session data is not
 *   kept as stale) and refetches;
 * - stale-on-error: `invalid`/`absent` keep the last valid items,
 *   observedAt and revision, mark `stale`; a failure before any success
 *   never invents data;
 * - mount/unmount: one DOM listener + one fallback interval exist while
 *   subscribed; the last unsubscribe removes both and cancels a queued
 *   follow-up read;
 * - sprite mapping helper: discriminated failure order and observedAt.
 *
 * Matrix (AC3 fixed scenario, before/after, no prior speedup promise):
 * - fixed 60 s scenario: one Sprite2D card (status line + asset field +
 *   texture control) and the Problems panel mounted; 4 scene-changed
 *   events and 4 unobserved changes at fixed timestamps;
 * - before model reproduces the legacy per-component polling literals
 *   (1500 ms card components, 5000 ms panel sprite poll, only 2 of 4
 *   surfaces listening to the scene event);
 * - after drives the real shared store with a fake clock/bridge;
 * - reports WASM calls/minute (getter + revision breakdown), refresh
 *   latency p95 (all changes and observed-event subset; nearest-rank,
 *   same rule as tools/pipeline-receipts/receipt-contract.mjs) and lost
 *   event deliveries (event × surface pairs with no invalidation path).
 *   Values are deterministic for the fixed scenario, not a browser/wall
 *   speedup claim.
 */

import {
  DIAGNOSTICS_CAPABILITY,
  DIAGNOSTICS_CAPABILITIES,
  DIAGNOSTICS_FALLBACK_MS,
  DiagnosticsObservationStore,
  spriteIssuesResultFromObservations,
  type DiagnosticsCapability,
  type DiagnosticsObservation,
  type DiagnosticsObservationDeps,
  type SpriteDiagnosticsObservations,
} from "./diagnostics-observation";
import type { DiagnosticListResult } from "./validation-center";

// ── tiny assertion helpers (same pattern as the other proofs) ───────

let assertions = 0;

function check(condition: boolean, label: string): void {
  assertions += 1;
  if (!condition) throw new Error(`assertion failed: ${label}`);
  console.log(`ok ${assertions} - ${label}`);
}

function eq(actual: unknown, expected: unknown, label: string): void {
  assertions += 1;
  const a = JSON.stringify(actual);
  const e = JSON.stringify(expected);
  if (a !== e) {
    throw new Error(`assertion failed: ${label} (got ${a}, want ${e})`);
  }
  console.log(`ok ${assertions} - ${label}`);
}

const IMAGES = DIAGNOSTICS_CAPABILITY.images;
const MATERIALS = DIAGNOSTICS_CAPABILITY.materials;
const TEXTURES = DIAGNOSTICS_CAPABILITY.textures;
const ALL_CAPABILITIES = [
  IMAGES,
  MATERIALS,
  TEXTURES,
] as const satisfies readonly DiagnosticsCapability[];

function available(error = "diag"): DiagnosticListResult {
  return {
    status: "available",
    items: [{ asset: "hero.png", error }],
  };
}

function emptyAvailable(): DiagnosticListResult {
  return { status: "available", items: [] };
}

function invalid(error = "corrupt payload"): DiagnosticListResult {
  return { status: "invalid", error };
}

function absent(error = "getter unavailable"): DiagnosticListResult {
  return { status: "absent", error };
}

async function flushMicrotasks(rounds = 40): Promise<void> {
  for (let i = 0; i < rounds; i += 1) await Promise.resolve();
}

// ── deterministic fake clock for the fallback interval ───────────────

class FakeClock {
  now = 0;
  private timers = new Map<
    number,
    { handler: () => void; every: number; next: number }
  >();
  private nextId = 1;

  readonly setInterval = (handler: () => void, every: number): number => {
    const id = this.nextId++;
    this.timers.set(id, { handler, every, next: this.now + every });
    return id;
  };

  readonly clearInterval = (id: number): void => {
    this.timers.delete(id);
  };

  intervalCount(): number {
    return this.timers.size;
  }

  fireDue(time: number): number {
    this.now = time;
    let fired = 0;
    for (const [id, timer] of [...this.timers]) {
      if (!this.timers.has(id)) continue;
      if (timer.next === time) {
        timer.next += timer.every;
        fired += 1;
        timer.handler();
      }
    }
    return fired;
  }

  async advance(ms: number): Promise<void> {
    const target = this.now + ms;
    for (;;) {
      let next = Number.POSITIVE_INFINITY;
      for (const timer of this.timers.values()) {
        next = Math.min(next, timer.next);
      }
      if (next > target) break;
      this.fireDue(next);
      await flushMicrotasks();
    }
    this.now = target;
    await flushMicrotasks();
  }
}

// ── harness ──────────────────────────────────────────────────────────

interface PendingRead {
  capability: DiagnosticsCapability;
  resolve: (result: DiagnosticListResult) => void;
}

interface Harness {
  store: DiagnosticsObservationStore;
  clock: FakeClock;
  results: Record<DiagnosticsCapability, DiagnosticListResult>;
  calls: Record<DiagnosticsCapability, number>;
  revisionState: { calls: number; value: string | null };
  epoch: { value: number };
  sceneListeners: Set<() => void>;
  pending: PendingRead[];
  manual: boolean;
  flush(): Promise<void>;
  emitSceneChanged(): void;
  resolveAll(): number;
  resolveCapability(
    capability: DiagnosticsCapability,
    result?: DiagnosticListResult,
  ): number;
}

function createHarness(opts: { manual?: boolean } = {}): Harness {
  const manual = opts.manual === true;
  const clock = new FakeClock();
  const results: Record<DiagnosticsCapability, DiagnosticListResult> = {
    [IMAGES]: emptyAvailable(),
    [MATERIALS]: emptyAvailable(),
    [TEXTURES]: emptyAvailable(),
  };
  const calls: Record<DiagnosticsCapability, number> = {
    [IMAGES]: 0,
    [MATERIALS]: 0,
    [TEXTURES]: 0,
  };
  const pending: PendingRead[] = [];
  const sceneListeners = new Set<() => void>();
  const revisionState = { calls: 0, value: "1:scene" as string | null };
  const epoch = { value: 1 };

  const deps: DiagnosticsObservationDeps = {
    readCapability: (capability) => {
      calls[capability] += 1;
      if (manual) {
        return new Promise<DiagnosticListResult>((resolve) => {
          pending.push({ capability, resolve });
        });
      }
      return Promise.resolve(results[capability]);
    },
    readRevision: () => {
      revisionState.calls += 1;
      return Promise.resolve(revisionState.value);
    },
    getSessionEpoch: () => epoch.value,
    now: () => clock.now,
    setInterval: clock.setInterval,
    clearInterval: clock.clearInterval,
    addSceneChangedListener: (handler) => {
      sceneListeners.add(handler);
      return () => {
        sceneListeners.delete(handler);
      };
    },
    fallbackMs: DIAGNOSTICS_FALLBACK_MS,
  };

  const store = new DiagnosticsObservationStore(deps);
  const harness: Harness = {
    store,
    clock,
    results,
    calls,
    revisionState,
    epoch,
    sceneListeners,
    pending,
    manual,
    flush: () => flushMicrotasks(),
    emitSceneChanged: () => {
      for (const listener of [...sceneListeners]) listener();
    },
    resolveAll: () => {
      const entries = pending.splice(0, pending.length);
      for (const entry of entries) entry.resolve(results[entry.capability]);
      return entries.length;
    },
    resolveCapability: (capability, result) => {
      let count = 0;
      for (let i = 0; i < pending.length;) {
        if (pending[i].capability === capability) {
          const [entry] = pending.splice(i, 1);
          entry.resolve(result ?? results[capability]);
          count += 1;
        } else {
          i += 1;
        }
      }
      return count;
    },
  };
  return harness;
}

// ── AC1: shared reads + single-flight per capability ─────────────────

async function proofSingleFlightAndSharing(): Promise<void> {
  const h = createHarness({ manual: true });
  h.results[IMAGES] = available("v1");
  h.results[MATERIALS] = available("v1");
  h.results[TEXTURES] = available("v1");
  const notified = { images: 0, materials: 0, textures: 0 };
  const unsubs = [
    h.store.subscribe(IMAGES, () => {
      notified.images += 1;
    }),
    h.store.subscribe(MATERIALS, () => {
      notified.materials += 1;
    }),
    h.store.subscribe(TEXTURES, () => {
      notified.textures += 1;
    }),
    // A second image consumer mounting in the same wave (SpriteAssetField
    // next to ComponentCard's status line) joins the single flight.
    h.store.subscribe(IMAGES, () => {
      notified.images += 1;
    }),
  ];
  await h.flush();

  eq(
    [h.calls[IMAGES], h.calls[MATERIALS], h.calls[TEXTURES]],
    [1, 1, 1],
    "single-flight: 4 subscribers in one mount wave issue one read per capability",
  );
  eq(h.revisionState.calls, 1, "mount wave shares one revision read");
  eq(h.pending.length, 3, "one in-flight read per capability, no duplicates");
  check(
    h.store.isRefreshing(IMAGES) && h.store.isRefreshing(TEXTURES),
    "in-flight reads are reported as refreshing (panel wave quiescence guard)",
  );
  check(
    h.store.isAttached() &&
      h.store.subscriberCount() === 4 &&
      h.sceneListeners.size === 1 &&
      h.clock.intervalCount() === 1,
    "mount: one shared scene listener + one fallback timer for all subscribers",
  );

  h.resolveAll();
  await h.flush();
  const images = h.store.getSnapshot(IMAGES);
  const materials = h.store.getSnapshot(MATERIALS);
  const textures = h.store.getSnapshot(TEXTURES);
  check(
    images.status === "available" &&
      images.items.length === 1 &&
      materials.status === "available" &&
      textures.status === "available" &&
      !images.stale &&
      images.observedAt === 0 &&
      images.revision === "1:scene",
    "shared observation: one publish feeds every subscriber",
  );
  check(
    h.store.getSnapshot(IMAGES) === images,
    "snapshot identity stable while unchanged (useSyncExternalStore-safe)",
  );
  check(
    !h.store.isRefreshing(IMAGES) && !h.store.isRefreshing(MATERIALS),
    "settled reads clear the refreshing marker before listeners run",
  );
  eq(
    [notified.images, notified.materials, notified.textures],
    [2, 1, 1],
    "all subscribers of a capability are notified",
  );

  // Two capabilities requested later reuse the one store; a new
  // subscriber for an already-fresh capability does not call the bridge.
  const unsubLate = h.store.subscribe(IMAGES, () => undefined);
  await h.flush();
  eq(
    h.calls[IMAGES],
    1,
    "late subscriber in same session/revision reuses fresh cache (no getter call)",
  );
  unsubLate();
  for (const unsubscribe of unsubs) unsubscribe();
  check(
    !h.store.isAttached() &&
      h.sceneListeners.size === 0 &&
      h.clock.intervalCount() === 0,
    "unmount: last unsubscribe removes listener and timer",
  );
}

// ── AC1/AC2: event invalidation + coalesced follow-up ────────────────

async function proofEventInvalidationCoalesces(): Promise<void> {
  const h = createHarness({ manual: true });
  h.results[IMAGES] = available("v1");
  h.results[MATERIALS] = available("v1");
  h.results[TEXTURES] = available("v1");
  const unsubs = ALL_CAPABILITIES.map((capability) =>
    h.store.subscribe(capability, () => undefined),
  );
  await h.flush();
  h.resolveAll();
  await h.flush();
  eq(h.calls[IMAGES], 1, "event proof baseline: one initial image read");

  // Scene event with new payload: old observation stays visible until the
  // fresh read lands, then replaces it.
  h.results[IMAGES] = available("v2");
  h.results[MATERIALS] = available("v2");
  h.results[TEXTURES] = available("v2");
  h.emitSceneChanged();
  await h.flush();
  eq(
    [h.calls[IMAGES], h.calls[MATERIALS], h.calls[TEXTURES]],
    [2, 2, 2],
    "scene event invalidates all subscribed capabilities once",
  );
  eq(
    h.store.getSnapshot(IMAGES).items[0]?.error,
    "v1",
    "in-flight invalidation keeps the previous observation visible (no flicker/clear)",
  );
  check(
    h.sceneListeners.size === 1,
    "one shared DOM listener serves all capabilities/subscribers",
  );

  // A second event arrives while the first read is still in flight: it
  // must not be lost (one queued follow-up, stale first result dropped).
  h.results[IMAGES] = available("v3");
  h.results[MATERIALS] = available("v3");
  h.results[TEXTURES] = available("v3");
  h.emitSceneChanged();
  await h.flush();
  eq(
    [h.calls[IMAGES], h.calls[TEXTURES]],
    [2, 2],
    "event mid-flight queues instead of issuing a parallel duplicate read",
  );

  // The first (pre-second-event) read finishes with v2: dropped.
  h.resolveCapability(IMAGES, available("v2"));
  h.resolveCapability(MATERIALS, available("v2"));
  h.resolveCapability(TEXTURES, available("v2"));
  await h.flush();
  eq(
    h.store.getSnapshot(IMAGES).items[0]?.error,
    "v1",
    "superseded read result is not published over the kept observation",
  );
  eq(
    [h.calls[IMAGES], h.calls[MATERIALS], h.calls[TEXTURES]],
    [3, 3, 3],
    "queued follow-up read starts once after the in-flight attempt settles",
  );
  eq(
    h.pending.length,
    3,
    "exactly one follow-up per capability (coalesced event burst)",
  );

  h.resolveAll();
  await h.flush();
  eq(
    [
      h.store.getSnapshot(IMAGES).items[0]?.error,
      h.store.getSnapshot(MATERIALS).items[0]?.error,
      h.store.getSnapshot(TEXTURES).items[0]?.error,
    ],
    ["v3", "v3", "v3"],
    "second event is not lost: fresh v3 observation lands",
  );

  for (const unsubscribe of unsubs) unsubscribe();
}

// ── AC1/AC2: revision + session invalidation ─────────────────────────

async function proofRevisionAndSessionInvalidation(): Promise<void> {
  const h = createHarness();
  h.results[IMAGES] = available("r1");
  h.results[MATERIALS] = available("r1");
  h.results[TEXTURES] = available("r1");
  const unsubs = ALL_CAPABILITIES.map((capability) =>
    h.store.subscribe(capability, () => undefined),
  );
  await h.flush();
  eq(
    [h.calls[IMAGES], h.calls[MATERIALS], h.calls[TEXTURES]],
    [1, 1, 1],
    "revision baseline: one read per capability",
  );
  eq(h.revisionState.calls, 1, "baseline: one shared revision read");
  const snapR1 = h.store.getSnapshot(IMAGES);
  eq(snapR1.items[0]?.error, "r1", "revision baseline: r1 diagnostic observed");

  // Unmount all, same revision remount: cache is reused, no getter calls.
  for (const unsubscribe of unsubs) unsubscribe();
  const unsubs2 = ALL_CAPABILITIES.map((capability) =>
    h.store.subscribe(capability, () => undefined),
  );
  await h.flush();
  eq(
    [h.calls[IMAGES], h.calls[MATERIALS], h.calls[TEXTURES]],
    [1, 1, 1],
    "same-revision remount reuses shared cache (no getter calls)",
  );
  check(
    h.store.getSnapshot(IMAGES) === snapR1,
    "same-revision remount keeps the same observation object",
  );
  for (const unsubscribe of unsubs2) unsubscribe();

  // Revision moved while unmounted: remount invalidates cache and
  // refetches, and a valid empty list replaces the old items.
  await h.clock.advance(1000);
  h.revisionState.value = "2:scene";
  h.results[IMAGES] = emptyAvailable();
  h.results[MATERIALS] = available("r2");
  h.results[TEXTURES] = available("r2");
  const unsubs3 = ALL_CAPABILITIES.map((capability) =>
    h.store.subscribe(capability, () => undefined),
  );
  await h.flush();
  eq(
    [h.calls[IMAGES], h.calls[MATERIALS], h.calls[TEXTURES]],
    [2, 2, 2],
    "changed-revision remount invalidates cache and refetches",
  );
  check(
    h.store.getSnapshot(IMAGES).items.length === 0 &&
      h.store.getSnapshot(IMAGES).observedAt === 1000 &&
      h.store.getSnapshot(IMAGES).revision === "2:scene",
    "new revision replaces old cached items even with a valid empty list",
  );

  // Revision change while mounted is detected by the slow fallback tick.
  h.revisionState.value = "3:scene";
  h.results[IMAGES] = available("r3");
  await h.clock.advance(DIAGNOSTICS_FALLBACK_MS);
  eq(
    h.store.getSnapshot(IMAGES).items[0]?.error,
    "r3",
    "fallback detects new revision and refetches",
  );

  for (const unsubscribe of unsubs3) unsubscribe();

  // Session change (connection epoch) resets the cache: old session data
  // is not carried as stale of the new session.
  const s = createHarness({ manual: true });
  s.results[IMAGES] = available("session1");
  const unsubSession = [
    s.store.subscribe(IMAGES, () => undefined),
    s.store.subscribe(MATERIALS, () => undefined),
    s.store.subscribe(TEXTURES, () => undefined),
  ];
  await s.flush();
  s.resolveAll();
  await s.flush();
  eq(
    s.store.getSnapshot(IMAGES).items[0]?.error,
    "session1",
    "session baseline: session1 observation",
  );

  s.epoch.value = 2;
  s.results[IMAGES] = available("session2");
  s.results[MATERIALS] = available("session2");
  s.results[TEXTURES] = available("session2");
  s.emitSceneChanged();
  check(
    s.store.getSnapshot(IMAGES).status === "pending" &&
      s.store.getSnapshot(IMAGES).items.length === 0 &&
      s.store.getSnapshot(IMAGES).observedAt === null,
    "new session resets old cache to pending/empty instead of showing stale old-session data",
  );
  await s.flush();
  eq(s.pending.length, 3, "new session refetches all subscribed capabilities");
  s.resolveAll();
  await s.flush();
  eq(
    s.store.getSnapshot(IMAGES).items[0]?.error,
    "session2",
    "new session observation lands",
  );
  for (const unsubscribe of unsubSession) unsubscribe();
}

// ── AC2: failure preserves stale correctly ───────────────────────────

async function proofFailureKeepsStale(): Promise<void> {
  const h = createHarness();
  h.results[IMAGES] = available("good");
  h.results[MATERIALS] = available("good");
  h.results[TEXTURES] = available("good");
  const unsubs = ALL_CAPABILITIES.map((capability) =>
    h.store.subscribe(capability, () => undefined),
  );
  await h.flush();
  check(
    h.store.getSnapshot(IMAGES).status === "available" &&
      h.store.getSnapshot(IMAGES).items[0]?.error === "good" &&
      h.store.getSnapshot(IMAGES).observedAt === 0,
    "stale baseline: good observation at t=0",
  );

  // Corrupt payload on the next fallback tick: keep items/timestamp,
  // surface error, mark stale.
  h.results[IMAGES] = invalid("image corrupt");
  await h.clock.advance(DIAGNOSTICS_FALLBACK_MS);
  const corrupt = h.store.getSnapshot(IMAGES);
  check(
    corrupt.status === "invalid" &&
      corrupt.error === "image corrupt" &&
      corrupt.items[0]?.error === "good" &&
      corrupt.observedAt === 0 &&
      corrupt.stale === true &&
      corrupt.settled === true,
    "invalid read keeps last valid items + observedAt, sets error/stale",
  );

  // Missing getter: same keep-last semantics.
  h.results[IMAGES] = absent("getter gone");
  await h.clock.advance(DIAGNOSTICS_FALLBACK_MS);
  const missing = h.store.getSnapshot(IMAGES);
  check(
    missing.status === "absent" &&
      missing.error === "getter gone" &&
      missing.items[0]?.error === "good" &&
      missing.observedAt === 0 &&
      missing.stale === true,
    "absent read keeps last valid items stale",
  );

  // Valid empty recovery clears only after a real available read.
  h.results[IMAGES] = emptyAvailable();
  await h.clock.advance(DIAGNOSTICS_FALLBACK_MS);
  const recovered = h.store.getSnapshot(IMAGES);
  check(
    recovered.status === "available" &&
      recovered.items.length === 0 &&
      recovered.error === null &&
      recovered.stale === false &&
      recovered.observedAt === DIAGNOSTICS_FALLBACK_MS * 3,
    "available empty recovery retires stale items and stamps new observedAt",
  );
  for (const unsubscribe of unsubs) unsubscribe();

  // Failure before any success: no invented data, stale stays false.
  const fresh = createHarness();
  fresh.results[IMAGES] = invalid("first corrupt");
  const unsubFresh = fresh.store.subscribe(IMAGES, () => undefined);
  await fresh.flush();
  const neverValid = fresh.store.getSnapshot(IMAGES);
  check(
    neverValid.status === "invalid" &&
      neverValid.items.length === 0 &&
      neverValid.observedAt === null &&
      neverValid.stale === false &&
      neverValid.error === "first corrupt" &&
      neverValid.settled === true,
    "failure before any success: empty observation, error only, stale false",
  );
  unsubFresh();
}

// ── AC2: mount/unmount cleanup + queued follow-up cancellation ──────

async function proofMountUnmountCleanup(): Promise<void> {
  const h = createHarness();
  const unsubImage = h.store.subscribe(IMAGES, () => undefined);
  const unsubMaterials = h.store.subscribe(MATERIALS, () => undefined);
  await h.flush();
  check(
    h.store.isAttached() &&
      h.store.subscriberCount() === 2 &&
      h.sceneListeners.size === 1 &&
      h.clock.intervalCount() === 1,
    "two capabilities mounted: one listener, one fallback timer",
  );

  unsubImage();
  check(
    h.store.isAttached() &&
      h.store.subscriberCount() === 1 &&
      h.sceneListeners.size === 1 &&
      h.clock.intervalCount() === 1,
    "partial unmount keeps shared listener/timer while another subscriber remains",
  );

  const callsBefore = { ...h.calls };
  unsubMaterials();
  check(
    !h.store.isAttached() &&
      h.store.subscriberCount() === 0 &&
      h.sceneListeners.size === 0 &&
      h.clock.intervalCount() === 0,
    "last unmount removes listener and fallback timer",
  );
  await h.clock.advance(DIAGNOSTICS_FALLBACK_MS * 4);
  eq(
    [h.calls[IMAGES], h.calls[MATERIALS]],
    [callsBefore[IMAGES], callsBefore[MATERIALS]],
    "no fallback reads after unmount",
  );

  // Queued follow-up (mid-flight event burst) is cancelled on unmount.
  const m = createHarness({ manual: true });
  const unsub = m.store.subscribe(IMAGES, () => undefined);
  await m.flush();
  m.resolveAll();
  await m.flush();
  const baselineCalls = m.calls[IMAGES];

  m.emitSceneChanged();
  await m.flush();
  eq(
    m.calls[IMAGES],
    baselineCalls + 1,
    "cleanup baseline: event starts one in-flight read",
  );
  m.emitSceneChanged();
  await m.flush();
  eq(
    m.calls[IMAGES],
    baselineCalls + 1,
    "mid-flight second event queues a follow-up (not a parallel read)",
  );
  unsub();
  // First read settles after unmount: its stale result is dropped and the
  // queued follow-up must not start.
  m.resolveAll();
  await m.flush();
  eq(
    m.calls[IMAGES],
    baselineCalls + 1,
    "unmount cancels the queued follow-up read",
  );
  eq(m.pending.length, 0, "no new in-flight read after unmount");
}

// ── sprite result mapping helper consumed by useProblems ────────────

function observation(
  capability: DiagnosticsCapability,
  status: DiagnosticsObservation["status"],
  items: Record<string, unknown>[],
  error: string | null,
  observedAt: number | null,
): DiagnosticsObservation {
  const settled = status !== "pending";
  return {
    capability,
    status,
    items,
    error,
    observedAt,
    revision: "1:scene",
    generation: 1,
    stale: error !== null && observedAt !== null,
    settled,
  };
}

function proofSpriteMapping(): void {
  const images = observation(
    IMAGES,
    "available",
    [{ asset: "ghost.png", error: "missing" }],
    null,
    1000,
  );
  const materials = observation(
    MATERIALS,
    "available",
    [{ entity: "entity e1", preset: "Flash", error: "not applied" }],
    null,
    1200,
  );
  const textures = observation(
    TEXTURES,
    "available",
    [
      {
        asset: "hero.png",
        profile: "pixel_art",
        applied: false,
        reason: "source_changed",
        filter: "",
      },
    ],
    null,
    1100,
  );
  const mapped = spriteIssuesResultFromObservations(
    { images, materials, textures },
    9,
  );
  check(
    mapped.status === "available" &&
      mapped.generation === 9 &&
      mapped.observedAt === 1000 &&
      mapped.issues.map((i) => i.id).join(",") ===
        "sprite-image-ghost.png,sprite-material-entity e1-Flash,texture-profile-hero.png-source_changed",
    "mapping: available observations map with shared mapper, min observedAt, generation",
  );

  const failedMaterials = {
    ...materials,
    status: "invalid" as const,
    error: "material corrupt",
  };
  const failed = spriteIssuesResultFromObservations(
    {
      images,
      materials: failedMaterials,
      textures: observation(TEXTURES, "absent", [], "texture missing", null),
    },
    10,
  );
  check(
    failed.status === "invalid" &&
      failed.error === "material corrupt" &&
      failed.generation === 10,
    "mapping: first failed capability in image→material→texture order decides invalid/absent",
  );

  const absentImages = spriteIssuesResultFromObservations(
    {
      images: observation(IMAGES, "absent", [], "image missing", null),
      materials,
      textures,
    },
    11,
  );
  check(
    absentImages.status === "absent" && absentImages.error === "image missing",
    "mapping: absent image capability is reported absent",
  );
}

// ── AC3: fixed-scenario before/after measurement ─────────────────────

const DURATION_MS = 60_000;
const LEGACY_CARD_POLL_MS = 1500;
const LEGACY_PANEL_POLL_MS = 5000;
const SCENE_EVENT_TIMES = [4000, 16000, 28000, 44000] as const;
const UNOBSERVED_CHANGE_TIMES = [8000, 22000, 34000, 52000] as const;

interface ScenarioMetrics {
  scenario: string;
  wasmCallsPerMinute: number;
  getterCalls: number;
  revisionCalls: number;
  refreshLatencyP95Ms: number;
  observedEventLatencyP95Ms: number;
  lostEventDeliveries: number;
  eventsWithMissedSurface: number;
}

function percentile95NearestRank(values: number[]): number {
  const sorted = [...values].sort((a, b) => a - b);
  const index = Math.max(0, Math.ceil(0.95 * sorted.length) - 1);
  return sorted[index];
}

interface LegacySurface {
  name: string;
  capabilities: readonly DiagnosticsCapability[];
  pollMs: number;
  listensToSceneEvent: boolean;
}

function measureLegacyBefore(): ScenarioMetrics {
  const surfaces: LegacySurface[] = [
    {
      name: "status",
      capabilities: [IMAGES, MATERIALS, TEXTURES],
      pollMs: LEGACY_CARD_POLL_MS,
      listensToSceneEvent: true,
    },
    {
      name: "asset",
      capabilities: [IMAGES],
      pollMs: LEGACY_CARD_POLL_MS,
      listensToSceneEvent: false,
    },
    {
      name: "texture",
      capabilities: [TEXTURES],
      pollMs: LEGACY_CARD_POLL_MS,
      listensToSceneEvent: true,
    },
    {
      name: "panel",
      capabilities: [IMAGES, MATERIALS, TEXTURES],
      pollMs: LEGACY_PANEL_POLL_MS,
      listensToSceneEvent: false,
    },
  ];

  // Legacy polling: initial poll at mount (t=0) + every interval < 60s;
  // scene-event listeners re-poll their own capabilities immediately.
  let getterCalls = 0;
  for (const surface of surfaces) {
    let triggers = 0;
    for (let t = 0; t < DURATION_MS; t += surface.pollMs) triggers += 1;
    if (surface.listensToSceneEvent) {
      triggers += SCENE_EVENT_TIMES.length;
    }
    getterCalls += triggers * surface.capabilities.length;
  }

  const changes = [
    ...SCENE_EVENT_TIMES.map((time) => ({ time, event: true })),
    ...UNOBSERVED_CHANGE_TIMES.map((time) => ({ time, event: false })),
  ].sort((a, b) => a.time - b.time);

  const nextPollAt = (time: number, pollMs: number): number =>
    Math.floor(time / pollMs) * pollMs + pollMs;

  const latencies: number[] = [];
  const observedLatencies: number[] = [];
  for (const change of changes) {
    let freshAt: number = change.time;
    for (const surface of surfaces) {
      const surfaceFreshAt =
        change.event && surface.listensToSceneEvent
          ? change.time
          : nextPollAt(change.time, surface.pollMs);
      freshAt = Math.max(freshAt, surfaceFreshAt);
    }
    const latency = freshAt - change.time;
    latencies.push(latency);
    if (change.event) observedLatencies.push(latency);
  }

  // Dual-owned legacy surfaces without a scene listener (asset field and
  // panel) miss every invalidation and wait for their poll.
  const blindPerEvent = surfaces.filter((s) => !s.listensToSceneEvent).length;
  const lostEventDeliveries = SCENE_EVENT_TIMES.length * blindPerEvent;
  const eventsWithMissedSurface = SCENE_EVENT_TIMES.length;

  return {
    scenario:
      "60s fixed: 1 Sprite2D card (status+asset+texture) + Problems panel; 4 scene events + 4 unobserved changes",
    wasmCallsPerMinute: getterCalls,
    getterCalls,
    revisionCalls: 0,
    refreshLatencyP95Ms: percentile95NearestRank(latencies),
    observedEventLatencyP95Ms: percentile95NearestRank(observedLatencies),
    lostEventDeliveries,
    eventsWithMissedSurface,
  };
}

async function measureSharedAfter(): Promise<ScenarioMetrics> {
  const clock = new FakeClock();
  const sceneListeners = new Set<() => void>();
  const calls: Record<DiagnosticsCapability, number> = {
    [IMAGES]: 0,
    [MATERIALS]: 0,
    [TEXTURES]: 0,
  };
  let revisionCalls = 0;
  let version = 0;
  let revisionCounter = 0;
  let revision = "0:probe";

  const payloadFor = (tag: number): DiagnosticListResult => ({
    status: "available",
    items: [{ asset: "probe.png", error: `v${tag}` }],
  });

  const store = new DiagnosticsObservationStore({
    readCapability: (capability) => {
      calls[capability] += 1;
      return Promise.resolve(payloadFor(version));
    },
    readRevision: () => {
      revisionCalls += 1;
      return Promise.resolve(revision);
    },
    getSessionEpoch: () => 1,
    now: () => clock.now,
    setInterval: clock.setInterval,
    clearInterval: clock.clearInterval,
    addSceneChangedListener: (handler) => {
      sceneListeners.add(handler);
      return () => {
        sceneListeners.delete(handler);
      };
    },
    fallbackMs: DIAGNOSTICS_FALLBACK_MS,
  });

  // Four mounted surfaces: status line (all 3), asset field (image),
  // texture control (texture), panel (all 3). They share the store.
  const surfaceCapabilities: Array<{
    name: string;
    capabilities: readonly DiagnosticsCapability[];
  }> = [
    {
      name: "status",
      capabilities: [IMAGES, MATERIALS, TEXTURES],
    },
    { name: "asset", capabilities: [IMAGES] },
    { name: "texture", capabilities: [TEXTURES] },
    {
      name: "panel",
      capabilities: [IMAGES, MATERIALS, TEXTURES],
    },
  ];
  const notifications = new Map<string, number>();
  const unsubs: Array<() => void> = [];
  for (const surface of surfaceCapabilities) {
    notifications.set(surface.name, 0);
    for (const capability of surface.capabilities) {
      unsubs.push(
        store.subscribe(capability, () => {
          notifications.set(
            surface.name,
            (notifications.get(surface.name) ?? 0) + 1,
          );
        }),
      );
    }
  }
  await flushMicrotasks();

  // The panel's initial base aggregator pass still reads the sprite slice
  // once (existing TASK-675 contract); count it in both scenarios.
  const baseAggregatorGetterCalls = 3;

  const surfaceVersion = (
    capabilities: readonly DiagnosticsCapability[],
  ): number | null => {
    const versions: Array<number | null> = capabilities.map((capability) => {
      const snap = store.getSnapshot(capability);
      if (snap.status !== "available" || snap.items.length === 0) return null;
      const match = /^v(\d+)$/.exec(String(snap.items[0]?.error ?? ""));
      return match ? Number(match[1]) : null;
    });
    if (versions.some((value) => value === null)) return null;
    return Math.min(...(versions as number[]));
  };

  const allSurfacesShow = (target: number): boolean =>
    surfaceCapabilities.every((surface) => {
      const shown = surfaceVersion(surface.capabilities);
      return shown !== null && shown >= target;
    });

  const changeTimes = [
    ...SCENE_EVENT_TIMES.map((time) => ({ time, event: true })),
    ...UNOBSERVED_CHANGE_TIMES.map((time) => ({ time, event: false })),
  ].sort((a, b) => a.time - b.time);
  const changeByTime = new Map<
    number,
    { version: number; event: boolean; changeAt: number }
  >();
  changeTimes.forEach((change, index) => {
    changeByTime.set(change.time, {
      version: index + 1,
      event: change.event,
      changeAt: change.time,
    });
  });

  const fallbackTicks: number[] = [];
  for (
    let t = DIAGNOSTICS_FALLBACK_MS;
    t < DURATION_MS;
    t += DIAGNOSTICS_FALLBACK_MS
  ) {
    fallbackTicks.push(t);
  }
  const boundaries = [
    ...new Set([...changeTimes.map((change) => change.time), ...fallbackTicks]),
  ].sort((a, b) => a - b);

  const pendingChanges: Array<{
    version: number;
    event: boolean;
    changeAt: number;
    latency?: number;
  }> = [...changeByTime.values()];
  let lostEventDeliveries = 0;
  let eventsWithMissedSurface = 0;

  for (const time of boundaries) {
    clock.now = time;
    const change = changeByTime.get(time);
    let notificationBaseline: Map<string, number> | null = null;
    if (change) {
      version = change.version;
      if (change.event) {
        revisionCounter += 1;
        revision = `${revisionCounter}:probe`;
        notificationBaseline = new Map(notifications);
        for (const listener of [...sceneListeners]) listener();
      }
    }
    clock.fireDue(time);
    await flushMicrotasks();

    if (change && change.event && notificationBaseline) {
      let missedThisEvent = false;
      for (const surface of surfaceCapabilities) {
        const before = notificationBaseline.get(surface.name) ?? 0;
        const after = notifications.get(surface.name) ?? 0;
        if (after === before) {
          lostEventDeliveries += 1;
          missedThisEvent = true;
        }
      }
      if (missedThisEvent) eventsWithMissedSurface += 1;
    }

    for (const pending of pendingChanges) {
      if (pending.latency === undefined && allSurfacesShow(pending.version)) {
        pending.latency = time - pending.changeAt;
      }
    }
  }

  for (const unsubscribe of unsubs) unsubscribe();

  for (const pending of pendingChanges) {
    check(
      pending.latency !== undefined,
      `AC3 after: change v${pending.version} at t=${pending.changeAt} observed (latency ${pending.latency}ms)`,
    );
  }

  const sharedGetterCalls = calls[IMAGES] + calls[MATERIALS] + calls[TEXTURES];
  const getterCalls = sharedGetterCalls + baseAggregatorGetterCalls;
  const latencies = pendingChanges.map((pending) => pending.latency ?? 0);
  const observedLatencies = pendingChanges
    .filter((pending) => pending.event)
    .map((pending) => pending.latency ?? 0);

  return {
    scenario:
      "60s fixed: 1 Sprite2D card (status+asset+texture) + Problems panel; 4 scene events + 4 unobserved changes",
    wasmCallsPerMinute: getterCalls + revisionCalls,
    getterCalls,
    revisionCalls,
    refreshLatencyP95Ms: percentile95NearestRank(latencies),
    observedEventLatencyP95Ms: percentile95NearestRank(observedLatencies),
    lostEventDeliveries,
    eventsWithMissedSurface,
  };
}

async function proofFixedScenarioMeasurement(): Promise<void> {
  const before = measureLegacyBefore();
  const after = await measureSharedAfter();
  console.log(`TASK721[before] ${JSON.stringify(before)}`);
  console.log(`TASK721[after] ${JSON.stringify(after)}`);

  eq(
    before.wasmCallsPerMinute,
    252,
    "AC3 before (fixed model): 252 WASM getter calls/min, no revision reads",
  );
  eq(
    after.getterCalls,
    51,
    "AC3 after: 51 getter calls/min (48 shared + 3 aggregator base pass)",
  );
  eq(after.revisionCalls, 16, "AC3 after: 16 shared revision reads/min");
  eq(
    after.wasmCallsPerMinute,
    67,
    "AC3 after: 67 total WASM calls/min (getters + shared revision)",
  );
  check(
    after.wasmCallsPerMinute < before.wasmCallsPerMinute,
    "AC3 fixed scenario: shared observation issues fewer WASM calls/min than legacy polling (measured, not promised)",
  );
  eq(
    before.refreshLatencyP95Ms,
    4000,
    "AC3 before: refresh latency p95 4000ms (panel poll dominates)",
  );
  eq(
    after.refreshLatencyP95Ms,
    3000,
    "AC3 after: refresh latency p95 3000ms overall (unobserved changes wait for slow fallback)",
  );
  eq(
    before.observedEventLatencyP95Ms,
    4000,
    "AC3 before: observed-event latency p95 4000ms",
  );
  eq(
    after.observedEventLatencyP95Ms,
    0,
    "AC3 after: observed-event latency p95 0ms (shared event invalidation at fixed fake-clock tick)",
  );
  eq(
    before.lostEventDeliveries,
    8,
    "AC3 before: 8 lost event deliveries (4 events × 2 surfaces without listener)",
  );
  eq(after.lostEventDeliveries, 0, "AC3 after: 0 lost event deliveries");
  eq(
    before.eventsWithMissedSurface,
    4,
    "AC3 before: 4 events with a missed surface",
  );
  eq(
    after.eventsWithMissedSurface,
    0,
    "AC3 after: 0 events with a missed surface",
  );
}

// ── main ─────────────────────────────────────────────────────────────

async function main(): Promise<void> {
  await proofSingleFlightAndSharing();
  await proofEventInvalidationCoalesces();
  await proofRevisionAndSessionInvalidation();
  await proofFailureKeepsStale();
  await proofMountUnmountCleanup();
  proofSpriteMapping();
  await proofFixedScenarioMeasurement();
  console.log(
    `DIAGNOSTICS-OBSERVATION NODE PROOF (TASK-721): PASS (${assertions} assertions)`,
  );
}

main().catch((cause: unknown) => {
  console.error(
    cause instanceof Error ? (cause.stack ?? cause.message) : String(cause),
  );
  process.exit(1);
});
