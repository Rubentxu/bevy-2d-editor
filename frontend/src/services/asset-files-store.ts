/**
 * Shared session-scoped asset-file catalog and OPFS byte reads (TASK-722).
 *
 * Before this store, every `useAssetFiles()` call owned an independent
 * `setInterval(..., 5000)` catalog poll and every `SpriteAssetField`
 * re-read its selected asset's bytes whenever its hook published a new
 * `files` array: AssetNavigator, SpriteAssetField and useGlobalSearch
 * (SearchTab / CommandPalette) multiplied the same OPFS reads, and an
 * import or delete made from one surface was invisible to the others
 * until their next poll.
 *
 * This module keeps the existing contracts — the `asset-files` service
 * functions, the `hot-reload-asset` event bus and the engine connection
 * epoch — and adds:
 *
 * - single-flight catalog: concurrent subscribers, mount waves and
 *   refreshes join one `listAssetFiles` flight; an invalidation arriving
 *   mid-flight drops the superseded result and coalesces into exactly one
 *   queued follow-up read;
 * - shared OPFS byte reads: per asset id, concurrent readers share the
 *   in-flight `readAssetFileBytes` call and the session cache (bounded
 *   LRU); an invalidation drops the cached bytes and supersedes any
 *   in-flight result;
 * - invalidation on asset changes: the existing `hot-reload-asset` bus
 *   (emitted by `importAssetFile`, `deleteAssetFile`, `setTextureProfile`)
 *   and the explicit `invalidate(assetIds?)` entry point (rename or any
 *   external mutation: pass the affected ids) drop the affected bytes and
 *   mark the catalog stale, then the catalog re-reads once (coalesced);
 * - session handling: a connection epoch change preserves the last
 *   catalog — marked stale, never silently reused as current — and
 *   starts a fresh read, while the session-scoped byte cache is dropped;
 *   old-session in-flight results can never publish;
 * - stale-on-error: a failed catalog read keeps the last valid files and
 *   timestamp and marks the observation stale (cause in `error`); a valid
 *   empty list is a success and clears stale;
 * - mount/unmount lifecycle: the `hot-reload-asset` listener and the slow
 *   5 s fallback timer exist only while at least one consumer is
 *   subscribed; the last unsubscribe releases both, cancels queued work
 *   and marks the kept catalog unverified for the next mount;
 * - slow fallback: every `ASSET_FILES_FALLBACK_MS` the attached store
 *   re-reads the catalog once to recover changes that emit no event
 *   (external OPFS writers / lost events).
 *
 * The controller is framework-free with injectable dependencies so the
 * node proof drives it with a deterministic fake clock/bus (TASK-722
 * AC3); the module singleton wires the real service, bus and epoch.
 */
import type { AssetFile } from "./asset-files";
import { listAssetFiles, readAssetFileBytes } from "./asset-files";
import { subscribe as subscribeHotReload } from "./hot-reload";
import { getLogicConnectionEpoch } from "./bridge-call";

/** Slow fallback cadence (same 5 s cadence as the legacy hook poll). */
export const ASSET_FILES_FALLBACK_MS = 5000;

/** Bounds the session byte cache (same 32 cap as asset-thumbnails). */
export const ASSET_BYTES_CACHE_LIMIT = 32;

/** Capability keys mirror the two OPFS-backed WASM reads the store shares. */
export const ASSET_FILE_CAPABILITY = {
  catalog: "list_asset_files",
  bytes: "read_asset_file_bytes",
} as const;

export type AssetCatalogStatus = "pending" | "available" | "failed";

/** One shared catalog observation. */
export interface AssetCatalogObservation {
  /** Last valid catalog (kept across failures/session changes, marked stale). */
  readonly files: AssetFile[];
  /** Last attempt outcome; `pending` before the first attempt settles. */
  readonly status: AssetCatalogStatus;
  /** Failure text of the last attempt, null after a valid read. */
  readonly error: string | null;
  /** Epoch ms of the last published valid read, null before any success. */
  readonly observedAt: number | null;
  /** True while the kept catalog is not confirmed current for the session. */
  readonly stale: boolean;
  /** True once at least one attempt (success or failure) has settled. */
  readonly settled: boolean;
  /**
   * Monotonic invalidation revision: bumped on every asset-file change
   * signal (import/delete/rename event), connection-epoch change and
   * detach. Consumers depending on derived reads (e.g. thumbnails) key on
   * it so a re-import with unchanged metadata still refreshes; ordinary
   * fallback reads that find the same catalog do not bump it.
   */
  readonly revision: number;
}

export interface AssetFilesStoreDeps {
  listFiles(): Promise<AssetFile[]>;
  readBytes(assetId: string): Promise<Uint8Array>;
  now(): number;
  setInterval(handler: () => void, ms: number): number;
  clearInterval(id: number): void;
  /** Subscribe to asset-change signals; handler receives the asset id. */
  addAssetChangedListener(handler: (assetId: string) => void): () => void;
  getSessionEpoch(): number;
  fallbackMs: number;
  byteCacheLimit: number;
}

function errorText(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function defaultDeps(): AssetFilesStoreDeps {
  return {
    listFiles: () => listAssetFiles(),
    readBytes: (assetId) => readAssetFileBytes(assetId),
    now: () => Date.now(),
    setInterval: (handler, ms) => {
      if (
        typeof window !== "undefined" &&
        typeof window.setInterval === "function"
      ) {
        return window.setInterval(handler, ms);
      }
      return globalThis.setInterval(handler, ms) as unknown as number;
    },
    clearInterval: (id) => {
      if (
        typeof window !== "undefined" &&
        typeof window.clearInterval === "function"
      ) {
        window.clearInterval(id);
        return;
      }
      globalThis.clearInterval(id as unknown as ReturnType<typeof setInterval>);
    },
    addAssetChangedListener: (handler) =>
      subscribeHotReload("hot-reload-asset", (event) => {
        if (event.type === "hot-reload-asset") handler(event.assetId);
      }),
    getSessionEpoch: () => getLogicConnectionEpoch(),
    fallbackMs: ASSET_FILES_FALLBACK_MS,
    byteCacheLimit: ASSET_BYTES_CACHE_LIMIT,
  };
}

function initialCatalogObservation(): AssetCatalogObservation {
  return {
    files: [],
    status: "pending",
    error: null,
    observedAt: null,
    stale: false,
    settled: false,
    revision: 0,
  };
}

function sameAssetFiles(a: AssetFile[], b: AssetFile[]): boolean {
  if (a === b) return true;
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i += 1) {
    const x = a[i];
    const y = b[i];
    if (
      x.id !== y.id ||
      x.path !== y.path ||
      x.name !== y.name ||
      x.kind !== y.kind ||
      x.mime_type !== y.mime_type ||
      x.size_bytes !== y.size_bytes
    ) {
      return false;
    }
  }
  return true;
}

function foldCatalogSuccess(
  previous: AssetCatalogObservation,
  list: AssetFile[],
  observedAt: number,
): AssetCatalogObservation {
  const files = sameAssetFiles(previous.files, list) ? previous.files : list;
  const unchanged =
    files === previous.files &&
    previous.status === "available" &&
    previous.error === null &&
    !previous.stale &&
    previous.settled;
  // Equality guard: an unchanged catalog keeps the previous observation
  // identity so idle fallback polls never re-render subscribers.
  if (unchanged) return previous;
  return {
    ...previous,
    files,
    status: "available",
    error: null,
    observedAt,
    stale: false,
    settled: true,
  };
}

function foldCatalogFailure(
  previous: AssetCatalogObservation,
  error: string,
): AssetCatalogObservation {
  // Failure keeps the last valid catalog (files + timestamp); `stale`
  // distinguishes "carrying previous data" from "never loaded".
  const stale = previous.observedAt !== null;
  if (
    previous.status === "failed" &&
    previous.error === error &&
    previous.stale === stale
  ) {
    return previous;
  }
  return {
    ...previous,
    status: "failed",
    error,
    stale,
    settled: true,
  };
}

interface InFlightCatalogRead {
  version: number;
  promise: Promise<void>;
}

interface CatalogSlot {
  observation: AssetCatalogObservation;
  /** Bumped on every read start/invalidation/reset: a read whose captured
   * version no longer matches must not publish. */
  version: number;
  inFlight: InFlightCatalogRead | null;
  /** Follow-up read queued when an invalidation arrives mid-flight. */
  queued: Promise<void> | null;
  invalidated: boolean;
}

type ByteOutcome =
  { ok: true; bytes: Uint8Array } | { ok: false; error: string };

interface InFlightByteRead {
  version: number;
  promise: Promise<ByteOutcome>;
}

interface ByteSlot {
  version: number;
  inFlight: InFlightByteRead | null;
  queued: Promise<ByteOutcome> | null;
  invalidated: boolean;
  bytes: Uint8Array | null;
  observedAt: number | null;
}

export class AssetFilesStore {
  private readonly deps: AssetFilesStoreDeps;
  private catalog: CatalogSlot;
  private readonly catalogListeners = new Set<() => void>();
  private readonly byteSlots = new Map<string, ByteSlot>();
  private attached = false;
  private removeAssetListener: (() => void) | null = null;
  private fallbackTimer: number | null = null;
  private sessionEpoch: number | null = null;

  constructor(deps: Partial<AssetFilesStoreDeps> = {}) {
    this.deps = { ...defaultDeps(), ...deps };
    this.catalog = this.initialCatalogSlot();
  }

  private initialCatalogSlot(): CatalogSlot {
    return {
      observation: initialCatalogObservation(),
      version: 0,
      inFlight: null,
      queued: null,
      invalidated: false,
    };
  }

  isAttached(): boolean {
    return this.attached;
  }

  subscriberCount(): number {
    return this.catalogListeners.size;
  }

  /** True while a catalog read is in flight, queued or invalidated. */
  isRefreshing(): boolean {
    const slot = this.catalog;
    return slot.inFlight !== null || slot.queued !== null || slot.invalidated;
  }

  getCatalogSnapshot(): AssetCatalogObservation {
    return this.catalog.observation;
  }

  /**
   * Subscribe to the shared catalog. The first subscriber attaches the
   * asset-change listener and the slow fallback timer; the last
   * unsubscribe releases both (AC2). Subscribing in the same mount wave
   * joins the one in-flight read; a late subscriber reuses the fresh
   * session cache without an OPFS read.
   */
  subscribeCatalog(listener: () => void): () => void {
    this.catalogListeners.add(listener);
    if (!this.attached) this.attach();
    this.syncSession();
    void this.ensureCatalogRead();
    let active = true;
    return () => {
      if (!active) return;
      active = false;
      if (!this.catalogListeners.delete(listener)) return;
      if (this.catalogListeners.size === 0) this.detach();
    };
  }

  /**
   * Explicit catalog refresh (retry, post-mutation refresh, fallback tick).
   * Joins an in-flight read when it was not invalidated after starting;
   * otherwise starts/queues exactly one read. Never rejects: failures are
   * published in the observation (`error`/`stale`), matching the legacy
   * hook `refresh` contract.
   */
  refreshCatalog(): Promise<void> {
    this.syncSession();
    return this.requestCatalogRead();
  }

  /**
   * Shared OPFS bytes read for one asset id. Returns cached session bytes
   * when available, joins the one in-flight read for that id, or starts
   * one; rejects with the read failure cause (legacy service contract)
   * after the failure is not cached.
   */
  async readBytes(assetId: string): Promise<Uint8Array> {
    this.syncSession();
    const outcome = await this.requestBytes(assetId);
    if (outcome.ok) return outcome.bytes;
    throw new Error(outcome.error);
  }

  /**
   * Invalidate the shared state after an asset-file mutation signal.
   * Without ids, every cached byte read and the catalog are invalidated;
   * with id(s) (import/delete/rename old+new ids) only those byte entries
   * are dropped. The catalog is always marked stale and re-read once for
   * subscribed consumers.
   */
  invalidate(assetIds?: string | readonly string[] | null): void {
    const sessionChanged = this.syncSession();
    if (assetIds === undefined || assetIds === null) {
      for (const assetId of [...this.byteSlots.keys()]) {
        this.invalidateBytes(assetId);
      }
    } else if (typeof assetIds === "string") {
      this.invalidateBytes(assetIds);
    } else {
      for (const assetId of assetIds) this.invalidateBytes(assetId);
    }
    // A session change already preserved the catalog, marked it stale and
    // scheduled a fresh read (which observes this post-mutation state); do
    // not double-invalidate/double-read for the same signal.
    if (!sessionChanged) this.invalidateCatalogForChange();
    if (this.catalogListeners.size > 0) void this.requestCatalogRead();
  }

  /** Release listeners/timers and reset state (tests/teardown). */
  dispose(): void {
    this.detach();
    this.catalogListeners.clear();
    this.catalog = this.initialCatalogSlot();
    this.byteSlots.clear();
    this.sessionEpoch = null;
  }

  private attach(): void {
    this.removeAssetListener = this.deps.addAssetChangedListener((assetId) => {
      this.invalidate(assetId);
    });
    this.fallbackTimer = this.deps.setInterval(() => {
      void this.refreshCatalog();
    }, this.deps.fallbackMs);
    this.attached = true;
  }

  private detach(): void {
    if (this.removeAssetListener) {
      this.removeAssetListener();
      this.removeAssetListener = null;
    }
    if (this.fallbackTimer !== null) {
      this.deps.clearInterval(this.fallbackTimer);
      this.fallbackTimer = null;
    }
    this.attached = false;

    // While detached, asset events may have been missed and the kept
    // catalog is no longer verified against OPFS: mark it stale (and
    // drop queued work) so the next mount refreshes and indicates it.
    const slot = this.catalog;
    slot.invalidated = true;
    slot.version += 1;
    slot.queued = null;
    const prev = slot.observation;
    if (prev.settled) {
      slot.observation = {
        ...prev,
        stale: prev.observedAt !== null ? true : prev.stale,
        revision: prev.revision + 1,
      };
    }
    // The session byte cache is not trusted without a listener: drop it
    // so the next mount rereads fresh OPFS bytes.
    for (const [assetId, byteSlot] of [...this.byteSlots]) {
      byteSlot.version += 1;
      byteSlot.invalidated = true;
      byteSlot.bytes = null;
      byteSlot.observedAt = null;
      if (byteSlot.inFlight === null && byteSlot.queued === null) {
        this.byteSlots.delete(assetId);
      }
    }
  }

  private notifyCatalog(): void {
    for (const listener of [...this.catalogListeners]) listener();
  }

  /**
   * A module/session reconnect (connection epoch change) preserves the
   * last catalog (marked stale so no view is silently outdated while the
   * fresh read lands) and starts a fresh read for subscribers; the
   * session-scoped byte cache is dropped and old-session in-flight
   * catalog/byte publications are superseded.
   */
  private syncSession(): boolean {
    const epoch = this.deps.getSessionEpoch();
    if (this.sessionEpoch === null) {
      this.sessionEpoch = epoch;
      return false;
    }
    if (epoch === this.sessionEpoch) return false;
    this.sessionEpoch = epoch;

    const slot = this.catalog;
    slot.version += 1;
    slot.invalidated = true;
    const prev = slot.observation;
    slot.observation = {
      ...prev,
      stale: prev.observedAt !== null ? true : prev.stale,
      revision: prev.revision + 1,
    };
    this.notifyCatalog();

    for (const [assetId, byteSlot] of [...this.byteSlots]) {
      byteSlot.version += 1;
      byteSlot.invalidated = true;
      byteSlot.bytes = null;
      byteSlot.observedAt = null;
      if (byteSlot.inFlight === null && byteSlot.queued === null) {
        this.byteSlots.delete(assetId);
      }
    }

    if (this.catalogListeners.size > 0) {
      void this.requestCatalogRead();
    }
    return true;
  }

  private ensureCatalogRead(): Promise<void> {
    const slot = this.catalog;
    const obs = slot.observation;
    const fresh =
      obs.settled &&
      obs.status === "available" &&
      obs.error === null &&
      !obs.stale &&
      !slot.invalidated &&
      slot.inFlight === null &&
      slot.queued === null;
    if (fresh) return Promise.resolve();
    return this.requestCatalogRead();
  }

  private requestCatalogRead(): Promise<void> {
    const slot = this.catalog;
    if (slot.inFlight) {
      if (slot.queued) return slot.queued;
      if (!slot.invalidated) {
        // Single-flight: a join during a non-invalidated flight shares it.
        return slot.inFlight.promise;
      }
      // Invalidated mid-flight: drop the stale result and queue exactly
      // one follow-up read after the in-flight attempt settles.
      const queued: Promise<void> = slot.inFlight.promise
        .catch(() => undefined)
        .then(() => {
          if (slot.queued !== queued) {
            if (slot.inFlight) return slot.inFlight.promise;
            return undefined;
          }
          slot.queued = null;
          if (slot.inFlight) return slot.inFlight.promise;
          return this.startCatalogRead();
        });
      slot.queued = queued;
      return queued;
    }
    return this.startCatalogRead();
  }

  private startCatalogRead(): Promise<void> {
    const slot = this.catalog;
    slot.invalidated = false;
    const version = ++slot.version;
    let entry: InFlightCatalogRead | null = null;
    const promise = this.deps
      .listFiles()
      .then(
        (files) => {
          if (slot.inFlight === entry) slot.inFlight = null;
          if (slot.version !== version) return; // superseded/invalidated
          slot.invalidated = false;
          const next = foldCatalogSuccess(
            slot.observation,
            files,
            this.deps.now(),
          );
          if (next !== slot.observation) {
            slot.observation = next;
            this.notifyCatalog();
          }
        },
        (error) => {
          if (slot.inFlight === entry) slot.inFlight = null;
          if (slot.version !== version) return;
          slot.invalidated = false;
          const next = foldCatalogFailure(slot.observation, errorText(error));
          if (next !== slot.observation) {
            slot.observation = next;
            this.notifyCatalog();
          }
        },
      )
      .finally(() => {
        if (slot.inFlight === entry) slot.inFlight = null;
      });
    entry = { version, promise };
    slot.inFlight = entry;
    return promise;
  }

  private invalidateCatalogForChange(): void {
    const slot = this.catalog;
    slot.invalidated = true;
    slot.version += 1;
    const prev = slot.observation;
    slot.observation = {
      ...prev,
      // Existing catalog stays visible while the coalesced re-read lands,
      // but it is explicitly marked stale until that read succeeds.
      stale: prev.observedAt !== null ? true : prev.stale,
      revision: prev.revision + 1,
    };
    this.notifyCatalog();
  }

  private invalidateBytes(assetId: string): void {
    const slot = this.byteSlots.get(assetId);
    if (!slot) return;
    slot.version += 1;
    slot.invalidated = true;
    slot.bytes = null;
    slot.observedAt = null;
  }

  private byteSlot(assetId: string): ByteSlot {
    let slot = this.byteSlots.get(assetId);
    if (!slot) {
      slot = {
        version: 0,
        inFlight: null,
        queued: null,
        invalidated: false,
        bytes: null,
        observedAt: null,
      };
      this.byteSlots.set(assetId, slot);
    }
    return slot;
  }

  private touchByteSlot(assetId: string, slot: ByteSlot): void {
    if (this.byteSlots.get(assetId) === slot) {
      this.byteSlots.delete(assetId);
      this.byteSlots.set(assetId, slot);
    }
  }

  private trimByteCache(): void {
    let cached = 0;
    for (const slot of this.byteSlots.values()) {
      if (slot.bytes !== null) cached += 1;
    }
    while (cached > this.deps.byteCacheLimit) {
      let evicted = false;
      for (const [assetId, slot] of [...this.byteSlots]) {
        if (slot.bytes === null) continue;
        if (slot.inFlight !== null || slot.queued !== null) continue;
        this.byteSlots.delete(assetId);
        cached -= 1;
        evicted = true;
        break;
      }
      if (!evicted) return;
    }
  }

  private requestBytes(assetId: string): Promise<ByteOutcome> {
    const slot = this.byteSlot(assetId);
    if (slot.inFlight) {
      if (slot.queued) return slot.queued;
      if (!slot.invalidated) {
        // Single-flight: concurrent readers of the same id share one flight.
        return slot.inFlight.promise;
      }
      const queued: Promise<ByteOutcome> = slot.inFlight.promise.then(() => {
        if (slot.queued !== queued) {
          if (slot.inFlight) return slot.inFlight.promise;
          return this.byteOutcomeFromSlot(slot);
        }
        slot.queued = null;
        if (slot.inFlight) return slot.inFlight.promise;
        return this.startBytesRead(slot, assetId);
      });
      slot.queued = queued;
      return queued;
    }
    if (slot.bytes !== null && !slot.invalidated) {
      this.touchByteSlot(assetId, slot);
      return Promise.resolve({ ok: true, bytes: slot.bytes });
    }
    return this.startBytesRead(slot, assetId);
  }

  private byteOutcomeFromSlot(slot: ByteSlot): ByteOutcome {
    if (slot.bytes !== null) return { ok: true, bytes: slot.bytes };
    return { ok: false, error: "asset bytes unavailable" };
  }

  private startBytesRead(
    slot: ByteSlot,
    assetId: string,
  ): Promise<ByteOutcome> {
    slot.invalidated = false;
    const version = ++slot.version;
    let entry: InFlightByteRead | null = null;
    const promise = this.deps
      .readBytes(assetId)
      .then(
        (bytes): ByteOutcome => ({ ok: true, bytes }),
        (error): ByteOutcome => ({ ok: false, error: errorText(error) }),
      )
      .then((outcome) => {
        if (slot.inFlight === entry) slot.inFlight = null;
        if (slot.version === version) {
          slot.invalidated = false;
          if (outcome.ok) {
            slot.observedAt = this.deps.now();
            if (this.attached) {
              slot.bytes = outcome.bytes;
              this.touchByteSlot(assetId, slot);
              this.trimByteCache();
            }
          }
        }
        // Release empty, idle slots so failed/detached reads do not leak.
        if (
          slot.bytes === null &&
          slot.inFlight === null &&
          slot.queued === null &&
          this.byteSlots.get(assetId) === slot
        ) {
          this.byteSlots.delete(assetId);
        }
        return outcome;
      });
    entry = { version, promise };
    slot.inFlight = entry;
    return promise;
  }
}

let sharedStore = new AssetFilesStore();

/** Snapshot of the process-wide shared asset-files catalog. */
export function getAssetFilesCatalogSnapshot(): AssetCatalogObservation {
  return sharedStore.getCatalogSnapshot();
}

/** Subscribe to the shared asset-files catalog. */
export function subscribeAssetFiles(listener: () => void): () => void {
  return sharedStore.subscribeCatalog(listener);
}

/** Explicit refresh of the shared asset-files catalog. */
export function refreshAssetFiles(): Promise<void> {
  return sharedStore.refreshCatalog();
}

/** Shared OPFS bytes read (single-flight/session-cached per asset id). */
export function readAssetFileBytesShared(assetId: string): Promise<Uint8Array> {
  return sharedStore.readBytes(assetId);
}

/**
 * Signal an asset-file mutation that did not go through the service's
 * `hot-reload-asset` emission (e.g. rename: pass old and new ids).
 */
export function invalidateAssetFiles(
  assetIds?: string | readonly string[] | null,
): void {
  sharedStore.invalidate(assetIds);
}

/** For tests: reset the process-wide shared store completely. */
export function __resetAssetFilesStoreForTests(): void {
  sharedStore.dispose();
  sharedStore = new AssetFilesStore();
}
