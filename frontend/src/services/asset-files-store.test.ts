/**
 * Headless node proof for the shared asset-file catalog and OPFS byte
 * reads (TASK-722). Bundled and run by the shared TASK-403 Node runner
 * (`node tools/pipeline-inventory/node-proofs.mjs --profile quick`).
 *
 * What is real: the framework-free `AssetFilesStore` (the exact
 * controller the module singleton wires to the asset-files service,
 * `hot-reload-asset` bus and engine connection epoch). What is simulated:
 * the OPFS list/bytes reads, connection epoch, asset-change listener and
 * clock/timers — deterministic fakes so mount/unmount, single-flight,
 * invalidation coalescing, session changes, failure retention and the AC3
 * fixed-scenario measurement are reproducible.
 *
 * Matrix (AC1):
 * - single-flight catalog: 3 consumers mounting in one wave issue one
 *   list_asset_files read; every subscriber reads the same snapshot
 *   identity; a late subscriber reuses the fresh session cache;
 * - single-flight OPFS bytes: concurrent readers of one asset id share
 *   one read_asset_file_bytes call; sequential reads hit the session
 *   cache; different ids are independent capabilities;
 * - invalidation on import/delete/rename: hot-reload asset signals and
 *   the explicit rename invalidation drop the affected bytes cache and
 *   mark the catalog stale/re-read once; a hook refresh right after the
 *   signal joins the event-triggered flight; an event arriving mid-flight
 *   coalesces into exactly one queued follow-up that drops the superseded
 *   result; an event during the follow-up coalesces again;
 * - lost-event recovery: an external OPFS change with no event is picked
 *   up by the slow 5 s fallback (shared by all consumers), while an
 *   unchanged fallback result keeps the observation identity (no notify);
 * - production wiring: an emission on the real hot-reload bus reaches
 *   the store's default asset-change listener.
 *
 * Matrix (AC2):
 * - session change (connection epoch): the last catalog is preserved
 *   (never blanked), marked stale, and a fresh read replaces it; the
 *   session byte cache is dropped; a pre-session in-flight result never
 *   publishes over the new session;
 * - failure retention: a failed catalog read keeps the last valid files
 *   and timestamp, marks stale with the cause, recovery clears stale and
 *   keeps the files reference, and a valid empty list is a success
 *   distinct from failure;
 * - listener release: one asset listener + one fallback timer while any
 *   consumer is subscribed; the last unsubscribe releases both and stops
 *   fallback reads; the catalog is preserved across detach but marked
 *   stale, and the next mount refreshes while showing the previous list
 *   with stale indication;
 * - the observation exposes `stale`/`error`/`revision` for every view to
 *   render its staleness indication.
 *
 * Matrix (AC3 fixed scenario, before/after, no prior speedup promise):
 * - fixed 60 s scenario: 4 catalog consumers (AssetNavigator, two
 *   SpriteAssetFields, SearchTab/useGlobalSearch) + 1 Asset Browser
 *   ThumbnailCell sharing one asset; 3 observed changes (import, rename,
 *   overwrite) + 1 unobserved external OPFS change;
 * - before model reproduces the legacy per-hook 5 s polling literals and
 *   the legacy SpriteAssetField bytes read on each hook files update;
 * - after drives the real shared store with a deterministic fake clock,
 *   fake OPFS reads and the real invalidation entry points;
 * - reports OPFS calls/minute (catalog + bytes breakdown), refresh
 *   latency p95 (all changes and observed-event subset; nearest-rank,
 *   same rule as diagnostics proof) and lost event deliveries.
 */

import type { AssetFile } from "./asset-files";
import {
  ASSET_FILES_FALLBACK_MS,
  AssetFilesStore,
  type AssetCatalogObservation,
  type AssetFilesStoreDeps,
} from "./asset-files-store";
import { emit as emitHotReload } from "./hot-reload";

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

async function flushMicrotasks(rounds = 50): Promise<void> {
  for (let i = 0; i < rounds; i += 1) await Promise.resolve();
}

function file(name: string, size = 100, mime = "image/png"): AssetFile {
  return {
    id: name,
    path: name,
    name,
    kind: "Texture",
    mime_type: mime,
    size_bytes: size,
  };
}

// ── deterministic fake clock (same shape as diagnostics proof) ──────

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

interface PendingFiles {
  resolve: (files: AssetFile[]) => void;
  reject: (e: unknown) => void;
}

interface PendingBytes {
  assetId: string;
  resolve: (bytes: Uint8Array) => void;
  reject: (e: unknown) => void;
}

interface Harness {
  store: AssetFilesStore;
  clock: FakeClock;
  files: {
    list: AssetFile[];
    calls: number;
    active: number;
    maxActive: number;
  };
  bytes: {
    values: Map<string, Uint8Array>;
    calls: Map<string, number>;
    active: Map<string, number>;
    maxActive: Map<string, number>;
    totalCalls: number;
  };
  epoch: { value: number };
  assetListeners: Set<(assetId: string) => void>;
  pendingFiles: PendingFiles[];
  pendingBytes: PendingBytes[];
  manual: boolean;
  flush(): Promise<void>;
  emitAssetChanged(assetId: string): void;
  resolveFiles(list: AssetFile[]): number;
  failFiles(error: string): number;
  resolveBytes(assetId: string, bytes?: Uint8Array): number;
  failBytes(assetId: string, error: string): number;
}

function createHarness(opts: { manual?: boolean } = {}): Harness {
  const manual = opts.manual === true;
  const clock = new FakeClock();
  const files = {
    list: [] as AssetFile[],
    calls: 0,
    active: 0,
    maxActive: 0,
  };
  const bytes = {
    values: new Map<string, Uint8Array>(),
    calls: new Map<string, number>(),
    active: new Map<string, number>(),
    maxActive: new Map<string, number>(),
    totalCalls: 0,
  };
  const epoch = { value: 1 };
  const assetListeners = new Set<(assetId: string) => void>();
  const pendingFiles: PendingFiles[] = [];
  const pendingBytes: PendingBytes[] = [];

  const listFiles = (): Promise<AssetFile[]> => {
    files.calls += 1;
    files.active += 1;
    files.maxActive = Math.max(files.maxActive, files.active);
    if (manual) {
      return new Promise<AssetFile[]>((resolve, reject) => {
        pendingFiles.push({
          resolve: (list) => {
            files.active -= 1;
            resolve(list);
          },
          reject: (e) => {
            files.active -= 1;
            reject(e);
          },
        });
      });
    }
    return Promise.resolve().then(() => {
      files.active -= 1;
      return files.list.slice();
    });
  };

  const readBytes = (assetId: string): Promise<Uint8Array> => {
    bytes.calls.set(assetId, (bytes.calls.get(assetId) ?? 0) + 1);
    bytes.totalCalls += 1;
    const active = (bytes.active.get(assetId) ?? 0) + 1;
    bytes.active.set(assetId, active);
    bytes.maxActive.set(
      assetId,
      Math.max(bytes.maxActive.get(assetId) ?? 0, active),
    );
    const finish = () => {
      bytes.active.set(
        assetId,
        Math.max(0, (bytes.active.get(assetId) ?? 1) - 1),
      );
    };
    if (manual) {
      return new Promise<Uint8Array>((resolve, reject) => {
        pendingBytes.push({
          assetId,
          resolve: (value) => {
            finish();
            resolve(value);
          },
          reject: (e) => {
            finish();
            reject(e);
          },
        });
      });
    }
    return Promise.resolve().then(() => {
      finish();
      const value = bytes.values.get(assetId);
      if (!value) throw new Error(`missing fake asset ${assetId}`);
      return value;
    });
  };

  const deps: AssetFilesStoreDeps = {
    listFiles,
    readBytes,
    now: () => clock.now,
    setInterval: clock.setInterval,
    clearInterval: clock.clearInterval,
    addAssetChangedListener: (handler) => {
      assetListeners.add(handler);
      return () => {
        assetListeners.delete(handler);
      };
    },
    getSessionEpoch: () => epoch.value,
    fallbackMs: ASSET_FILES_FALLBACK_MS,
    byteCacheLimit: 32,
  };

  const store = new AssetFilesStore(deps);
  const harness: Harness = {
    store,
    clock,
    files,
    bytes,
    epoch,
    assetListeners,
    pendingFiles,
    pendingBytes,
    manual,
    flush: () => flushMicrotasks(),
    emitAssetChanged: (assetId) => {
      for (const listener of [...assetListeners]) listener(assetId);
    },
    resolveFiles: (list) => {
      const entries = pendingFiles.splice(0, pendingFiles.length);
      for (const entry of entries) entry.resolve(list);
      return entries.length;
    },
    failFiles: (error) => {
      const entries = pendingFiles.splice(0, pendingFiles.length);
      for (const entry of entries) entry.reject(new Error(error));
      return entries.length;
    },
    resolveBytes: (assetId, value) => {
      let count = 0;
      for (let i = 0; i < pendingBytes.length;) {
        if (pendingBytes[i].assetId === assetId) {
          const [entry] = pendingBytes.splice(i, 1);
          entry.resolve(value ?? bytes.values.get(assetId) ?? new Uint8Array());
          count += 1;
        } else {
          i += 1;
        }
      }
      return count;
    },
    failBytes: (assetId, error) => {
      let count = 0;
      for (let i = 0; i < pendingBytes.length;) {
        if (pendingBytes[i].assetId === assetId) {
          const [entry] = pendingBytes.splice(i, 1);
          entry.reject(new Error(error));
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

// ── AC1: single-flight catalog + shared OPFS bytes ───────────────────

async function proofSingleFlightAndSharing(): Promise<void> {
  const h = createHarness({ manual: true });
  const filesV1 = [file("hero.png", 120), file("bg.png", 80)];
  const notified = [0, 0, 0];
  const unsubs = [
    h.store.subscribeCatalog(() => {
      notified[0] += 1;
    }),
    h.store.subscribeCatalog(() => {
      notified[1] += 1;
    }),
    h.store.subscribeCatalog(() => {
      notified[2] += 1;
    }),
  ];
  await h.flush();

  eq(
    h.files.calls,
    1,
    "single-flight: 3 consumers mounting in one wave issue one list_asset_files read",
  );
  eq(h.pendingFiles.length, 1, "one in-flight catalog read, no duplicates");
  check(
    h.store.isAttached() &&
      h.store.subscriberCount() === 3 &&
      h.assetListeners.size === 1 &&
      h.clock.intervalCount() === 1,
    "one asset listener + one fallback timer shared by all consumers",
  );
  eq(
    h.store.getCatalogSnapshot().settled,
    false,
    "initial observation is not settled before the first read lands",
  );
  check(
    h.store.isRefreshing(),
    "in-flight catalog read is reported as refreshing",
  );

  h.resolveFiles(filesV1);
  await h.flush();
  const snap = h.store.getCatalogSnapshot();
  check(
    snap.status === "available" &&
      snap.files.length === 2 &&
      snap.files[0].id === "hero.png" &&
      snap.error === null &&
      !snap.stale &&
      snap.settled &&
      snap.observedAt === 0 &&
      snap.revision === 0,
    "shared catalog observation published to every consumer",
  );
  check(
    h.store.getCatalogSnapshot() === snap,
    "snapshot identity stable while unchanged (useSyncExternalStore-safe)",
  );
  eq(notified, [1, 1, 1], "each subscriber notified once on publish");
  check(!h.store.isRefreshing(), "settled read clears the refreshing marker");

  const unsubLate = h.store.subscribeCatalog(() => {
    notified[0] += 1;
  });
  await h.flush();
  eq(
    h.files.calls,
    1,
    "late subscriber in same session reuses fresh cache (no OPFS read)",
  );
  check(
    h.store.getCatalogSnapshot() === snap,
    "late subscriber shares the same observation object",
  );
  unsubLate();

  h.bytes.values.set("hero.png", new Uint8Array([1, 2, 3]));
  const bytesA = h.store.readBytes("hero.png");
  const bytesB = h.store.readBytes("hero.png");
  await h.flush();
  eq(
    h.bytes.calls.get("hero.png"),
    1,
    "single-flight: concurrent readers of the same asset share one read_asset_file_bytes call",
  );
  eq(h.pendingBytes.length, 1, "one in-flight byte read per asset id");
  h.resolveBytes("hero.png", new Uint8Array([1, 2, 3]));
  const [a, b] = await Promise.all([bytesA, bytesB]);
  check(
    a.length === 3 && a[0] === 1 && b === a,
    "both readers receive the same shared bytes",
  );
  await h.flush();
  eq(h.bytes.calls.get("hero.png"), 1, "no duplicate byte read after sharing");
  const cached = await h.store.readBytes("hero.png");
  check(
    cached === a && h.bytes.calls.get("hero.png") === 1,
    "session cache serves subsequent reads without an OPFS call",
  );

  h.bytes.values.set("bg.png", new Uint8Array([9]));
  const bgRead = h.store.readBytes("bg.png");
  await h.flush();
  eq(
    h.bytes.calls.get("bg.png"),
    1,
    "a different asset id is its own single-flight capability",
  );
  h.resolveBytes("bg.png", new Uint8Array([9]));
  await bgRead;

  for (const unsubscribe of unsubs) unsubscribe();
  check(
    !h.store.isAttached() &&
      h.assetListeners.size === 0 &&
      h.clock.intervalCount() === 0,
    "last unsubscribe releases the asset listener and the fallback timer",
  );
}

// ── AC1: import/delete/rename invalidation ───────────────────────────

async function proofInvalidationImportDeleteRename(): Promise<void> {
  const h = createHarness({ manual: true });
  const unsubs = [
    h.store.subscribeCatalog(() => undefined),
    h.store.subscribeCatalog(() => undefined),
  ];
  await h.flush();
  h.resolveFiles([file("hero.png", 100)]);
  await h.flush();

  h.bytes.values.set("hero.png", new Uint8Array([1]));
  const firstBytes = h.store.readBytes("hero.png");
  await h.flush();
  h.resolveBytes("hero.png", new Uint8Array([1]));
  await firstBytes;
  eq(h.bytes.calls.get("hero.png"), 1, "baseline: hero bytes read once");

  // 1) import signal for a new asset
  const revisionBeforeImport = h.store.getCatalogSnapshot().revision;
  h.emitAssetChanged("enemy.png");
  check(
    h.store.getCatalogSnapshot().stale === true &&
      h.store.getCatalogSnapshot().revision === revisionBeforeImport + 1,
    "import signal marks catalog stale and bumps invalidation revision",
  );
  eq(
    h.pendingFiles.length,
    1,
    "import signal starts exactly one coalesced catalog re-read",
  );
  const refreshAfterImport = h.store.refreshCatalog();
  await h.flush();
  eq(
    h.files.calls,
    2,
    "refresh right after import joins the event-triggered flight (single-flight)",
  );
  h.resolveFiles([file("hero.png", 100), file("enemy.png", 50)]);
  await refreshAfterImport;
  await h.flush();
  check(
    h.store.getCatalogSnapshot().files.some((f) => f.id === "enemy.png") &&
      !h.store.getCatalogSnapshot().stale,
    "import publishes refreshed catalog and clears stale",
  );
  await h.store.readBytes("hero.png");
  eq(
    h.bytes.calls.get("hero.png"),
    1,
    "unrelated import keeps cached bytes for other assets",
  );

  // 2) delete signal for hero.png: bytes cache dropped + catalog re-read
  h.bytes.values.set("hero.png", new Uint8Array([2, 2]));
  h.emitAssetChanged("hero.png");
  const afterDelete = h.store.readBytes("hero.png");
  await h.flush();
  eq(
    h.bytes.calls.get("hero.png"),
    2,
    "delete invalidation drops cached bytes; next reader issues a fresh OPFS read",
  );
  eq(h.pendingFiles.length, 1, "delete signal coalesces one catalog re-read");
  h.resolveBytes("hero.png", new Uint8Array([2, 2]));
  const freshBytes = await afterDelete;
  check(
    freshBytes.length === 2 && freshBytes[0] === 2,
    "reader receives fresh bytes after delete invalidation",
  );
  h.resolveFiles([file("enemy.png", 50)]);
  await h.flush();
  check(
    h.store.getCatalogSnapshot().files.length === 1 &&
      h.store.getCatalogSnapshot().files[0].id === "enemy.png",
    "delete publishes catalog without the deleted asset",
  );

  // 3) rename invalidation (explicit old+new ids, same store path)
  h.bytes.values.set("enemy.png", new Uint8Array([7]));
  const enemyBaseline = h.store.readBytes("enemy.png");
  await h.flush();
  h.resolveBytes("enemy.png", new Uint8Array([7]));
  await enemyBaseline;
  eq(h.bytes.calls.get("enemy.png"), 1, "rename baseline: enemy bytes cached");

  h.bytes.values.set("enemy.png", new Uint8Array([8]));
  h.bytes.values.set("enemy2.png", new Uint8Array([8]));
  const revisionBeforeRename = h.store.getCatalogSnapshot().revision;
  h.store.invalidate(["enemy.png", "enemy2.png"]);
  check(
    h.store.getCatalogSnapshot().stale === true &&
      h.store.getCatalogSnapshot().revision === revisionBeforeRename + 1,
    "rename invalidation marks catalog stale and bumps revision",
  );
  const oldIdRead = h.store.readBytes("enemy.png");
  await h.flush();
  eq(
    h.bytes.calls.get("enemy.png"),
    2,
    "rename invalidation drops the old-id cached bytes",
  );
  h.resolveBytes("enemy.png", new Uint8Array([8]));
  await oldIdRead;
  const newIdRead = h.store.readBytes("enemy2.png");
  await h.flush();
  eq(
    h.bytes.calls.get("enemy2.png"),
    1,
    "rename invalidation makes the new id read fresh OPFS bytes",
  );
  h.resolveBytes("enemy2.png", new Uint8Array([8]));
  await newIdRead;
  eq(
    h.pendingFiles.length,
    1,
    "rename invalidation triggers one catalog re-read",
  );
  h.resolveFiles([file("enemy2.png", 50)]);
  await h.flush();
  check(
    h.store.getCatalogSnapshot().files[0]?.id === "enemy2.png" &&
      !h.store.getCatalogSnapshot().stale,
    "rename publishes the updated catalog",
  );

  for (const unsubscribe of unsubs) unsubscribe();
}

// ── AC1: mid-flight invalidation coalesces into one follow-up ────────

async function proofMidFlightInvalidationCoalesces(): Promise<void> {
  const h = createHarness({ manual: true });
  const unsubs = [
    h.store.subscribeCatalog(() => undefined),
    h.store.subscribeCatalog(() => undefined),
  ];
  await h.flush();
  h.resolveFiles([file("hero.png", 100)]);
  await h.flush();

  void h.store.refreshCatalog();
  await h.flush();
  eq(h.files.calls, 2, "baseline: explicit refresh starts one catalog read");
  eq(h.pendingFiles.length, 1, "one in-flight catalog read");

  h.emitAssetChanged("enemy.png");
  await h.flush();
  eq(
    h.files.calls,
    2,
    "event mid-flight queues instead of starting a parallel read",
  );
  eq(h.pendingFiles.length, 1, "no overlapping catalog read");
  check(
    h.store.getCatalogSnapshot().stale === true,
    "catalog marked stale while the coalesced follow-up is pending",
  );

  // Superseded pre-event read settles: dropped, one follow-up starts.
  h.resolveFiles([file("hero.png", 100)]);
  await h.flush();
  check(
    h.store.getCatalogSnapshot().files.length === 1,
    "superseded pre-event read result is not published",
  );
  eq(
    h.files.calls,
    3,
    "queued follow-up read starts once after the in-flight attempt settles",
  );
  eq(
    h.pendingFiles.length,
    1,
    "exactly one follow-up read (coalesced event burst)",
  );

  // A second event during the follow-up coalesces again.
  h.emitAssetChanged("bg.png");
  await h.flush();
  eq(
    h.files.calls,
    3,
    "event during the follow-up does not start a parallel read",
  );
  h.resolveFiles([file("hero.png", 100), file("enemy.png", 50)]);
  await h.flush();
  eq(
    h.files.calls,
    4,
    "follow-up superseded by second event is followed by one more read",
  );
  eq(
    h.pendingFiles.length,
    1,
    "still one in-flight read after coalescing two events",
  );
  h.resolveFiles([
    file("hero.png", 100),
    file("enemy.png", 50),
    file("bg.png", 20),
  ]);
  await h.flush();
  check(
    h.store.getCatalogSnapshot().files.some((f) => f.id === "bg.png") &&
      !h.store.getCatalogSnapshot().stale,
    "fresh post-event catalog lands after coalesced follow-ups",
  );
  check(h.files.maxActive <= 1, "never more than one catalog read in flight");

  for (const unsubscribe of unsubs) unsubscribe();
}

// ── AC1: lost-event recovery through the slow fallback ───────────────

async function proofSlowFallbackRecoversLostEvent(): Promise<void> {
  const h = createHarness();
  h.files.list = [file("hero.png", 100)];
  const unsubs = [
    h.store.subscribeCatalog(() => undefined),
    h.store.subscribeCatalog(() => undefined),
    h.store.subscribeCatalog(() => undefined),
  ];
  await h.flush();
  eq(
    h.files.calls,
    1,
    "fallback baseline: one shared initial read for 3 consumers",
  );

  // External OPFS write with no event: only the slow fallback can see it.
  h.files.list = [file("hero.png", 100), file("external.png", 30)];
  await h.clock.advance(ASSET_FILES_FALLBACK_MS);
  eq(
    h.files.calls,
    2,
    "slow fallback re-reads once (shared by all consumers) to recover a lost event",
  );
  check(
    h.store.getCatalogSnapshot().files.some((f) => f.id === "external.png"),
    "lost-event change recovered through slow fallback",
  );

  let lateNotified = 0;
  const unsubLate = h.store.subscribeCatalog(() => {
    lateNotified += 1;
  });
  await h.flush();
  await h.clock.advance(ASSET_FILES_FALLBACK_MS);
  eq(h.files.calls, 3, "fallback re-reads once per interval while attached");
  eq(
    lateNotified,
    0,
    "unchanged fallback result keeps observation identity (no notification/re-render)",
  );

  for (const unsubscribe of [...unsubs, unsubLate]) unsubscribe();
  await h.clock.advance(ASSET_FILES_FALLBACK_MS * 5);
  eq(h.files.calls, 3, "fallback timer stops once the last consumer detaches");
}

// ── AC2: session change preserves catalog, drops byte cache ──────────

async function proofSessionPreservesCatalogAndDropsBytes(): Promise<void> {
  const h = createHarness({ manual: true });
  const unsubs = [
    h.store.subscribeCatalog(() => undefined),
    h.store.subscribeCatalog(() => undefined),
  ];
  await h.flush();
  h.resolveFiles([file("hero.png", 100)]);
  await h.flush();

  h.bytes.values.set("hero.png", new Uint8Array([1]));
  const session1Bytes = h.store.readBytes("hero.png");
  await h.flush();
  h.resolveBytes("hero.png", new Uint8Array([1]));
  await session1Bytes;
  eq(h.bytes.calls.get("hero.png"), 1, "session 1: hero bytes read once");

  const revisionBefore = h.store.getCatalogSnapshot().revision;
  h.epoch.value = 2;
  h.files.list = [file("hero.png", 100), file("post-reconnect.png", 40)];
  const refreshPromise = h.store.refreshCatalog();
  check(
    h.store.getCatalogSnapshot().files.length === 1 &&
      h.store.getCatalogSnapshot().files[0].id === "hero.png",
    "session change preserves the last catalog (no blank view)",
  );
  check(
    h.store.getCatalogSnapshot().stale === true &&
      h.store.getCatalogSnapshot().revision === revisionBefore + 1,
    "preserved catalog is marked stale after the session change",
  );
  await h.flush();
  eq(
    h.pendingFiles.length,
    1,
    "session change triggers one fresh catalog read",
  );

  h.bytes.values.set("hero.png", new Uint8Array([2]));
  const session2Bytes = h.store.readBytes("hero.png");
  await h.flush();
  eq(
    h.bytes.calls.get("hero.png"),
    2,
    "session change drops the session byte cache (fresh OPFS read)",
  );
  h.resolveBytes("hero.png", new Uint8Array([2]));
  const fresh = await session2Bytes;
  check(fresh[0] === 2, "new-session byte read lands fresh bytes");

  h.resolveFiles(h.files.list);
  await refreshPromise;
  await h.flush();
  check(
    h.store.getCatalogSnapshot().files.length === 2 &&
      !h.store.getCatalogSnapshot().stale &&
      h.store.getCatalogSnapshot().error === null,
    "fresh session catalog replaces the preserved one and clears stale",
  );

  for (const unsubscribe of unsubs) unsubscribe();
}

async function proofOldSessionInFlightNeverPublishes(): Promise<void> {
  const h = createHarness({ manual: true });
  const unsub = h.store.subscribeCatalog(() => undefined);
  await h.flush();
  h.resolveFiles([file("old.png", 10)]);
  await h.flush();

  void h.store.refreshCatalog();
  await h.flush();
  eq(h.pendingFiles.length, 1, "old-session read pending");

  h.epoch.value = 2;
  h.files.list = [file("new.png", 20)];
  void h.store.refreshCatalog();
  await h.flush();
  check(
    h.store.getCatalogSnapshot().files[0]?.id === "old.png" &&
      h.store.getCatalogSnapshot().stale === true,
    "session change preserves catalog while old-session read is still in flight",
  );

  h.resolveFiles([file("old-session.png", 10)]);
  await h.flush();
  check(
    h.store.getCatalogSnapshot().files[0]?.id === "old.png",
    "old-session in-flight result never publishes after session change",
  );
  eq(
    h.pendingFiles.length,
    1,
    "new-session follow-up read starts once after old read settles",
  );
  h.resolveFiles([file("new.png", 20)]);
  await h.flush();
  check(
    h.store.getCatalogSnapshot().files[0]?.id === "new.png" &&
      !h.store.getCatalogSnapshot().stale,
    "new-session catalog lands",
  );
  unsub();
}

// ── AC2: stale-on-error retention + recovery + valid empty list ──────

async function proofFailureKeepsStaleAndRecovers(): Promise<void> {
  const h = createHarness({ manual: true });
  const unsub = h.store.subscribeCatalog(() => undefined);
  await h.flush();
  h.resolveFiles([file("hero.png", 100)]);
  await h.flush();
  const good = h.store.getCatalogSnapshot();

  h.clock.now = 1234;
  const failPromise = h.store.refreshCatalog();
  await h.flush();
  h.failFiles("OPFS list failed: quota");
  await failPromise;
  await h.flush();
  const failed = h.store.getCatalogSnapshot();
  check(
    failed.files === good.files &&
      failed.observedAt === good.observedAt &&
      failed.status === "failed" &&
      failed.error === "OPFS list failed: quota" &&
      failed.stale === true &&
      failed.settled === true,
    "failed refresh keeps last valid files/timestamp and marks stale with cause",
  );

  h.clock.now = 2000;
  const recoverPromise = h.store.refreshCatalog();
  await h.flush();
  h.resolveFiles([file("hero.png", 100)]);
  await recoverPromise;
  await h.flush();
  const recovered = h.store.getCatalogSnapshot();
  check(
    recovered !== failed &&
      recovered.stale === false &&
      recovered.error === null &&
      recovered.status === "available" &&
      recovered.files === good.files &&
      recovered.observedAt === 2000,
    "recovery clears stale/error keeping identical files reference",
  );

  const emptyPromise = h.store.refreshCatalog();
  await h.flush();
  h.resolveFiles([]);
  await emptyPromise;
  await h.flush();
  check(
    h.store.getCatalogSnapshot().files.length === 0 &&
      h.store.getCatalogSnapshot().error === null &&
      h.store.getCatalogSnapshot().status === "available" &&
      !h.store.getCatalogSnapshot().stale,
    "valid empty list is a success distinct from a failure",
  );
  unsub();
}

// ── AC2: listener release + stale preserved catalog across detach ────

async function proofDetachReleasesListenersAndPreservesCatalog(): Promise<void> {
  const h = createHarness({ manual: true });
  const unsub1 = h.store.subscribeCatalog(() => undefined);
  const unsub2 = h.store.subscribeCatalog(() => undefined);
  await h.flush();
  h.resolveFiles([file("hero.png", 100)]);
  await h.flush();

  h.bytes.values.set("hero.png", new Uint8Array([1]));
  const bytes1 = h.store.readBytes("hero.png");
  await h.flush();
  h.resolveBytes("hero.png", new Uint8Array([1]));
  await bytes1;
  eq(h.clock.intervalCount(), 1, "one fallback timer while attached");
  eq(h.assetListeners.size, 1, "one asset listener while attached");

  unsub1();
  check(
    h.store.isAttached() &&
      h.assetListeners.size === 1 &&
      h.clock.intervalCount() === 1,
    "listeners stay while any consumer remains",
  );
  unsub2();
  check(
    !h.store.isAttached() &&
      h.assetListeners.size === 0 &&
      h.clock.intervalCount() === 0,
    "last unsubscribe releases asset listener + fallback timer",
  );
  check(
    h.store.getCatalogSnapshot().files.length === 1 &&
      h.store.getCatalogSnapshot().stale === true,
    "catalog preserved across detach but marked stale (may have missed events)",
  );

  const remount = h.store.subscribeCatalog(() => undefined);
  await h.flush();
  eq(
    h.pendingFiles.length,
    1,
    "remount after detach starts a fresh catalog read",
  );
  check(
    h.store.getCatalogSnapshot().files.length === 1 &&
      h.store.getCatalogSnapshot().stale === true,
    "remounted view shows previous catalog with stale indication until fresh read lands",
  );
  h.resolveFiles([file("hero.png", 100), file("late.png", 20)]);
  await h.flush();
  check(
    h.store.getCatalogSnapshot().files.length === 2 &&
      !h.store.getCatalogSnapshot().stale,
    "remount fresh read lands and clears stale",
  );

  h.bytes.values.set("hero.png", new Uint8Array([2]));
  const bytes2 = h.store.readBytes("hero.png");
  await h.flush();
  eq(
    h.bytes.calls.get("hero.png"),
    2,
    "byte cache released on detach; remount rereads fresh OPFS bytes",
  );
  h.resolveBytes("hero.png", new Uint8Array([2]));
  await bytes2;
  remount();
}

// ── AC1: production hot-reload-asset bus wiring ──────────────────────

async function proofDefaultHotReloadBusWiring(): Promise<void> {
  const clock = new FakeClock();
  const filesState = { list: [file("hero.png", 100)], calls: 0 };
  let readBytesCalls = 0;
  const store = new AssetFilesStore({
    listFiles: () => {
      filesState.calls += 1;
      return Promise.resolve(filesState.list.slice());
    },
    readBytes: () => {
      readBytesCalls += 1;
      return Promise.resolve(new Uint8Array([1]));
    },
    now: () => clock.now,
    setInterval: clock.setInterval,
    clearInterval: clock.clearInterval,
    getSessionEpoch: () => 1,
    // addAssetChangedListener is NOT overridden: this proof exercises
    // the real service/hot-reload default wiring (TASK-722 AC1).
  });
  const unsubscribe = store.subscribeCatalog(() => undefined);
  await flushMicrotasks();
  eq(filesState.calls, 1, "default wiring baseline: one catalog read");
  const firstBytes = await store.readBytes("hero.png");
  check(
    firstBytes[0] === 1 && readBytesCalls === 1,
    "default wiring baseline: one OPFS byte read cached",
  );

  filesState.list = [file("hero.png", 100), file("imported.png", 30)];
  emitHotReload({ type: "hot-reload-asset", assetId: "imported.png" });
  await flushMicrotasks();
  eq(
    filesState.calls,
    2,
    "real hot-reload-asset bus emission invalidates and re-reads the catalog",
  );
  check(
    store.getCatalogSnapshot().files.some((f) => f.id === "imported.png"),
    "catalog reflects the imported asset after the bus signal",
  );
  await store.readBytes("hero.png");
  eq(readBytesCalls, 1, "bus signal for another asset keeps cached bytes");

  filesState.list = [file("hero.png", 200), file("imported.png", 30)];
  emitHotReload({ type: "hot-reload-asset", assetId: "hero.png" });
  await flushMicrotasks();
  await store.readBytes("hero.png");
  eq(
    readBytesCalls,
    2,
    "bus signal for the asset drops its cached bytes; next read re-fetches from OPFS",
  );
  unsubscribe();
  eq(
    clock.intervalCount(),
    0,
    "default wiring detach releases the fallback timer",
  );
}

// ── AC3: fixed-scenario before/after measurement ─────────────────────

const DURATION_MS = 60_000;
const LEGACY_POLL_MS = 5000;

const SCENARIO_CHANGES = [
  { key: "import", at: 6000, event: true },
  { key: "rename", at: 21000, event: true },
  { key: "overwrite", at: 36000, event: true },
  { key: "unobserved", at: 53000, event: false },
] as const;

interface ScenarioMetrics {
  scenario: string;
  catalogCalls: number;
  bytesCalls: number;
  totalOpfsCalls: number;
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

function measureLegacyBefore(): ScenarioMetrics {
  // 4 catalog consumers (AssetNavigator, 2 SpriteAssetFields,
  // SearchTab/useGlobalSearch) each polled every 5 s; each legacy
  // SpriteAssetField reran its thumbnail effect on every files update
  // and re-read read_asset_file_bytes; the Asset Browser ThumbnailCell
  // read once on mount.
  const catalogConsumers = 4;
  const spriteFieldConsumers = 2;
  const thumbnailMountReads = 1;
  const pollTicksPerConsumer = DURATION_MS / LEGACY_POLL_MS; // t=0,5..55s
  const catalogCalls = catalogConsumers * pollTicksPerConsumer;
  const bytesCalls =
    spriteFieldConsumers * pollTicksPerConsumer + thumbnailMountReads;

  const nextPollAt = (time: number): number =>
    Math.floor(time / LEGACY_POLL_MS) * LEGACY_POLL_MS + LEGACY_POLL_MS;
  const latencies = SCENARIO_CHANGES.map(
    (change) => nextPollAt(change.at) - change.at,
  );
  const observedLatencies = SCENARIO_CHANGES.filter(
    (change) => change.event,
  ).map((change) => nextPollAt(change.at) - change.at);
  const observedChanges = SCENARIO_CHANGES.filter((change) => change.event);
  const lostEventDeliveries = observedChanges.length * catalogConsumers;
  const eventsWithMissedSurface = observedChanges.length;

  return {
    scenario:
      "60s fixed: 4 catalog consumers (AssetNavigator + 2 SpriteAssetFields + SearchTab) + 1 ThumbnailCell; 3 observed changes (import/rename/overwrite) + 1 unobserved change",
    catalogCalls,
    bytesCalls,
    totalOpfsCalls: catalogCalls + bytesCalls,
    refreshLatencyP95Ms: percentile95NearestRank(latencies),
    observedEventLatencyP95Ms: percentile95NearestRank(observedLatencies),
    lostEventDeliveries,
    eventsWithMissedSurface,
  };
}

const HERO_V1 = file("hero.png", 100);
const HERO_V2 = file("hero.png", 200);
const ENEMY = file("enemy.png", 50);
const ENEMY2 = file("enemy2.png", 50);
const EXTERNAL = file("external.png", 30);

async function measureSharedAfter(): Promise<ScenarioMetrics> {
  const clock = new FakeClock();
  let currentFiles: AssetFile[] = [HERO_V1];
  let catalogCalls = 0;
  let bytesCalls = 0;
  const assetListeners = new Set<(assetId: string) => void>();

  const store = new AssetFilesStore({
    listFiles: () => {
      catalogCalls += 1;
      return Promise.resolve(currentFiles.slice());
    },
    readBytes: () => {
      bytesCalls += 1;
      return Promise.resolve(new Uint8Array([1, 2, 3]));
    },
    now: () => clock.now,
    setInterval: clock.setInterval,
    clearInterval: clock.clearInterval,
    addAssetChangedListener: (handler) => {
      assetListeners.add(handler);
      return () => {
        assetListeners.delete(handler);
      };
    },
    getSessionEpoch: () => 1,
    fallbackMs: ASSET_FILES_FALLBACK_MS,
    byteCacheLimit: 32,
  });

  const surfaces: Array<{ name: string; spriteField: boolean }> = [
    { name: "AssetNavigator", spriteField: false },
    { name: "SpriteAssetFieldA", spriteField: true },
    { name: "SpriteAssetFieldB", spriteField: true },
    { name: "SearchTab(useGlobalSearch)", spriteField: false },
  ];
  const notifications = new Map<string, number>();
  const spriteDeps = new Map<
    string,
    { files: AssetFile[] | null; revision: number | null }
  >();
  const unsubs: Array<() => void> = [];
  for (const surface of surfaces) {
    notifications.set(surface.name, 0);
    if (surface.spriteField) {
      spriteDeps.set(surface.name, { files: null, revision: null });
    }
    unsubs.push(
      store.subscribeCatalog(() => {
        notifications.set(
          surface.name,
          (notifications.get(surface.name) ?? 0) + 1,
        );
        if (!surface.spriteField) return;
        const snap = store.getCatalogSnapshot();
        const deps = spriteDeps.get(surface.name)!;
        if (deps.files === snap.files && deps.revision === snap.revision)
          return;
        deps.files = snap.files;
        deps.revision = snap.revision;
        // SpriteAssetField thumbnail effect: only when the asset exists.
        if (snap.files.some((f) => f.id === "hero.png")) {
          void store.readBytes("hero.png").catch(() => undefined);
        }
      }),
    );
  }
  // Asset Browser ThumbnailCell mounts once and reads hero bytes.
  void store.readBytes("hero.png").catch(() => undefined);
  await flushMicrotasks(60);

  const emitAssetChanged = (assetId: string): void => {
    for (const listener of [...assetListeners]) listener(assetId);
  };

  const changePlan = [
    {
      key: "import",
      at: 6000,
      event: true,
      apply: () => {
        currentFiles = [HERO_V1, ENEMY];
        emitAssetChanged("enemy.png");
      },
      ready: (snap: AssetCatalogObservation) =>
        snap.files.some((f) => f.id === "enemy.png"),
    },
    {
      key: "rename",
      at: 21000,
      event: true,
      apply: () => {
        currentFiles = [HERO_V1, ENEMY2];
        store.invalidate(["enemy.png", "enemy2.png"]);
      },
      ready: (snap: AssetCatalogObservation) =>
        snap.files.some((f) => f.id === "enemy2.png") &&
        !snap.files.some((f) => f.id === "enemy.png"),
    },
    {
      key: "overwrite",
      at: 36000,
      event: true,
      apply: () => {
        currentFiles = [HERO_V2, ENEMY2];
        emitAssetChanged("hero.png");
      },
      ready: (snap: AssetCatalogObservation) =>
        snap.files.find((f) => f.id === "hero.png")?.size_bytes === 200,
    },
    {
      key: "unobserved",
      at: 53000,
      event: false,
      apply: () => {
        currentFiles = [HERO_V2, ENEMY2, EXTERNAL];
      },
      ready: (snap: AssetCatalogObservation) =>
        snap.files.some((f) => f.id === "external.png"),
    },
  ];

  const pending = changePlan.map((change) => ({
    ...change,
    latency: undefined as number | undefined,
  }));

  const fallbackTicks: number[] = [];
  for (
    let t = ASSET_FILES_FALLBACK_MS;
    t < DURATION_MS;
    t += ASSET_FILES_FALLBACK_MS
  ) {
    fallbackTicks.push(t);
  }
  const boundaries = [
    ...new Set([...changePlan.map((change) => change.at), ...fallbackTicks]),
  ].sort((a, b) => a - b);

  let lostEventDeliveries = 0;
  let eventsWithMissedSurface = 0;

  for (const time of boundaries) {
    clock.now = time;
    const changesNow = pending.filter((change) => change.at === time);
    const observedNow = changesNow.filter((change) => change.event);
    const baseline = observedNow.length > 0 ? new Map(notifications) : null;
    for (const change of changesNow) change.apply();
    clock.fireDue(time);
    await flushMicrotasks(60);

    if (baseline) {
      let missedThisEvent = false;
      for (const surface of surfaces) {
        const before = baseline.get(surface.name) ?? 0;
        const after = notifications.get(surface.name) ?? 0;
        if (after === before) {
          lostEventDeliveries += 1;
          missedThisEvent = true;
        }
      }
      if (missedThisEvent) eventsWithMissedSurface += 1;
    }

    for (const change of pending) {
      if (
        change.latency === undefined &&
        change.ready(store.getCatalogSnapshot())
      ) {
        change.latency = clock.now - change.at;
      }
    }
  }

  for (const unsubscribe of unsubs) unsubscribe();
  check(
    !store.isAttached() &&
      assetListeners.size === 0 &&
      clock.intervalCount() === 0,
    "AC3 cleanup: scenario unmount releases store listeners and timer",
  );

  for (const change of pending) {
    check(
      change.latency !== undefined,
      `AC3 after: change ${change.key} at t=${change.at} observed (latency ${change.latency}ms)`,
    );
  }

  const latencies = pending.map((change) => change.latency ?? 0);
  const observedLatencies = pending
    .filter((change) => change.event)
    .map((change) => change.latency ?? 0);

  return {
    scenario:
      "60s fixed: 4 catalog consumers (AssetNavigator + 2 SpriteAssetFields + SearchTab) + 1 ThumbnailCell; 3 observed changes (import/rename/overwrite) + 1 unobserved change",
    catalogCalls,
    bytesCalls,
    totalOpfsCalls: catalogCalls + bytesCalls,
    refreshLatencyP95Ms: percentile95NearestRank(latencies),
    observedEventLatencyP95Ms: percentile95NearestRank(observedLatencies),
    lostEventDeliveries,
    eventsWithMissedSurface,
  };
}

async function proofFixedScenarioMeasurement(): Promise<void> {
  const before = measureLegacyBefore();
  const after = await measureSharedAfter();
  console.log(`TASK722[before] ${JSON.stringify(before)}`);
  console.log(`TASK722[after] ${JSON.stringify(after)}`);

  eq(
    before.catalogCalls,
    48,
    "AC3 before (fixed model): 48 list_asset_files calls/min (4 consumers x 12 polls)",
  );
  eq(
    before.bytesCalls,
    25,
    "AC3 before: 25 read_asset_file_bytes calls/min (2 sprite fields x 12 updates + 1 thumbnail mount)",
  );
  eq(before.totalOpfsCalls, 73, "AC3 before: 73 total OPFS calls/min");
  eq(
    after.catalogCalls,
    15,
    "AC3 after: 15 shared catalog calls/min (1 initial + 11 fallback + 3 observed changes)",
  );
  eq(
    after.bytesCalls,
    2,
    "AC3 after: 2 shared byte reads/min (1 initial shared + 1 after hero overwrite invalidation)",
  );
  eq(after.totalOpfsCalls, 17, "AC3 after: 17 total OPFS calls/min");
  check(
    after.totalOpfsCalls < before.totalOpfsCalls,
    "AC3 fixed scenario: shared store issues fewer OPFS calls/min than legacy polling (measured, not promised)",
  );
  eq(
    before.refreshLatencyP95Ms,
    4000,
    "AC3 before: refresh latency p95 4000ms (next legacy 5s poll)",
  );
  eq(
    after.refreshLatencyP95Ms,
    2000,
    "AC3 after: refresh latency p95 2000ms overall (unobserved change recovered by slow fallback)",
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
    12,
    "AC3 before: 12 lost event deliveries (3 observed changes x 4 consumers without listener)",
  );
  eq(after.lostEventDeliveries, 0, "AC3 after: 0 lost event deliveries");
  eq(
    before.eventsWithMissedSurface,
    3,
    "AC3 before: 3 events with a missed surface",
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
  await proofInvalidationImportDeleteRename();
  await proofMidFlightInvalidationCoalesces();
  await proofSlowFallbackRecoversLostEvent();
  await proofSessionPreservesCatalogAndDropsBytes();
  await proofOldSessionInFlightNeverPublishes();
  await proofFailureKeepsStaleAndRecovers();
  await proofDetachReleasesListenersAndPreservesCatalog();
  await proofDefaultHotReloadBusWiring();
  await proofFixedScenarioMeasurement();
  console.log(
    `ASSET-FILES-STORE NODE PROOF (TASK-722): PASS (${assertions} assertions)`,
  );
}

main().catch((cause: unknown) => {
  console.error(
    cause instanceof Error ? (cause.stack ?? cause.message) : String(cause),
  );
  process.exit(1);
});
