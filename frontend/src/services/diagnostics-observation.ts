/**
 * Shared diagnostics observation (TASK-721): one session/revision-scoped
 * read flow for the three global sprite diagnostics getters consumed by
 * ComponentCard (status line), SpriteAssetField, TextureProfileControl and
 * the Problems panel (`useProblems`).
 *
 * Before this store each mounted surface owned its own `setInterval`
 * (1500 ms in the three card components, 5000 ms in `useProblems`):
 * N cards multiplied the same global reads, and only two of the four
 * surfaces listened to `bevy-scene-changed`. This module keeps the
 * existing contracts (gateway reads, shared decoder, DOM event) and adds:
 *
 * - single-flight per capability: concurrent subscribers/events join the
 *   one in-flight bridge read for a getter;
 * - shared per-capability observations: every subscriber reads the same
 *   snapshot (stable identity while unchanged, safe for
 *   `useSyncExternalStore`);
 * - invalidation by event and by revision: `bevy-scene-changed` and a
 *   changed scene revision token invalidate the cached observation so the
 *   next read is fresh (never a reused pre-change snapshot); a connection
 *   epoch change starts a clean session (old session data is dropped, not
 *   shown as stale of the new one);
 * - stale-on-error: a failed read (`invalid`/`absent`) keeps the last
 *   valid items and timestamp for the UI and marks the observation stale,
 *   matching the keep-last contracts of the components and TASK-675;
 * - mount/unmount lifecycle: the DOM listener and slow fallback timer
 *   exist only while at least one subscriber is mounted;
 * - slow fallback: every `DIAGNOSTICS_FALLBACK_MS` the subscribed
 *   capabilities are re-read once to catch changes that emit no event and
 *   do not move the scene revision (e.g. preview/asset reloads).
 *
 * The controller is framework-free with injectable dependencies so the
 * node proof can drive a fixed fake clock/bridge deterministically
 * (TASK-721 AC3); the module singleton wires the real gateway/events.
 */
import {
  getBridgeFnTyped,
  getEditorGateway,
  SCENE_CHANGED_EVENT,
} from "./EditorGateway";
import { getLogicConnectionEpoch } from "../engine-bridge";
import {
  decodeDiagnosticList,
  mapSpriteDiagnostics,
  type DiagnosticListResult,
  type SpriteIssuesResult,
} from "./validation-center";

/** Capability keys mirror the three WASM diagnostic getters. */
export const DIAGNOSTICS_CAPABILITY = {
  images: "get_sprite_image_diagnostics",
  materials: "get_sprite_material_diagnostics",
  textures: "get_texture_profile_diagnostics",
} as const;

export type DiagnosticsCapability =
  (typeof DIAGNOSTICS_CAPABILITY)[keyof typeof DIAGNOSTICS_CAPABILITY];

export const DIAGNOSTICS_CAPABILITIES: readonly DiagnosticsCapability[] = [
  DIAGNOSTICS_CAPABILITY.images,
  DIAGNOSTICS_CAPABILITY.materials,
  DIAGNOSTICS_CAPABILITY.textures,
];

/**
 * Slow fallback cadence for changes no event/revision reports. Kept at the
 * existing degraded-revision cadence (TASK-53 5 s) and the previous
 * `useProblems` sprite cadence; slower than the old 1500 ms card polls.
 */
export const DIAGNOSTICS_FALLBACK_MS = 5000;

/** One capability's shared observation. */
export interface DiagnosticsObservation {
  readonly capability: DiagnosticsCapability;
  /** Last attempt outcome; `pending` before the first attempt settles. */
  readonly status: "pending" | DiagnosticListResult["status"];
  /** Last valid decoded list; kept (stale) when a later attempt fails. */
  readonly items: Record<string, unknown>[];
  /** Failure text of the last attempt, null after a valid read. */
  readonly error: string | null;
  /** Epoch ms of the last valid read, null before any success. */
  readonly observedAt: number | null;
  /** Scene revision token captured for the last valid read. */
  readonly revision: string | null;
  /** Generation (version) of the read that produced this observation. */
  readonly generation: number;
  /** True when a failed attempt is carrying over a previous valid read. */
  readonly stale: boolean;
  /** True once at least one attempt (success or failure) has settled. */
  readonly settled: boolean;
}

export interface DiagnosticsObservationDeps {
  readCapability(
    capability: DiagnosticsCapability,
  ): Promise<DiagnosticListResult>;
  readRevision(): Promise<string | null>;
  getSessionEpoch(): number;
  now(): number;
  setInterval(handler: () => void, ms: number): number;
  clearInterval(id: number): void;
  addSceneChangedListener(handler: () => void): () => void;
  fallbackMs: number;
}

function errorText(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

async function readCapabilityFromBridge(
  capability: DiagnosticsCapability,
): Promise<DiagnosticListResult> {
  const bridgeFn = getBridgeFnTyped(capability);
  if (typeof bridgeFn !== "function") {
    return {
      status: "absent",
      error: `${capability} unavailable: export not available`,
    };
  }
  try {
    const raw = await bridgeFn();
    const decoded = decodeDiagnosticList(raw);
    if (decoded.status === "available") return decoded;
    return { status: decoded.status, error: `${capability}: ${decoded.error}` };
  } catch (error) {
    return {
      status: "absent",
      error: `${capability} unavailable: ${errorText(error)}`,
    };
  }
}

function defaultDeps(): DiagnosticsObservationDeps {
  return {
    readCapability: readCapabilityFromBridge,
    readRevision: () => getEditorGateway().getSceneRevision(),
    getSessionEpoch: () => getLogicConnectionEpoch(),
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
    addSceneChangedListener: (handler) => {
      if (
        typeof window === "undefined" ||
        typeof window.addEventListener !== "function"
      ) {
        return () => {};
      }
      window.addEventListener(SCENE_CHANGED_EVENT, handler);
      return () => {
        if (typeof window.removeEventListener === "function") {
          window.removeEventListener(SCENE_CHANGED_EVENT, handler);
        }
      };
    },
    fallbackMs: DIAGNOSTICS_FALLBACK_MS,
  };
}

function initialObservation(
  capability: DiagnosticsCapability,
): DiagnosticsObservation {
  return {
    capability,
    status: "pending",
    items: [],
    error: null,
    observedAt: null,
    revision: null,
    generation: 0,
    stale: false,
    settled: false,
  };
}

function foldObservation(
  previous: DiagnosticsObservation,
  result: DiagnosticListResult,
  revision: string | null,
  observedAt: number,
  generation: number,
): DiagnosticsObservation {
  if (result.status === "available") {
    return {
      capability: previous.capability,
      status: "available",
      items: result.items,
      error: null,
      observedAt,
      revision,
      generation,
      stale: false,
      settled: true,
    };
  }
  // Failure keeps the last valid observation (items + timestamp +
  // revision) and surfaces the error: the UI never clears a known
  // diagnostic because one poll failed.
  return {
    capability: previous.capability,
    status: result.status,
    items: previous.items,
    error: result.error,
    observedAt: previous.observedAt,
    revision: previous.revision,
    generation,
    stale: previous.observedAt !== null,
    settled: true,
  };
}

interface InFlightRead {
  version: number;
  promise: Promise<void>;
}

interface Slot {
  observation: DiagnosticsObservation;
  /** Bumped on every read start and every invalidation: a read whose
   * captured version no longer matches must not publish. */
  version: number;
  inFlight: InFlightRead | null;
  /** Follow-up read queued when an invalidation arrives mid-flight. */
  queued: Promise<void> | null;
  pendingRevision: string | null | undefined;
  /** Revision the latest started/queued read targets; guards a second
   * concurrent mount wave from re-invalidating an already-targeted read. */
  readForRevision: string | null | undefined;
  invalidated: boolean;
}

export class DiagnosticsObservationStore {
  private readonly deps: DiagnosticsObservationDeps;
  private readonly slots = new Map<DiagnosticsCapability, Slot>();
  private readonly listeners = new Map<
    DiagnosticsCapability,
    Set<() => void>
  >();
  private totalSubscribers = 0;
  private attached = false;
  private removeSceneListener: (() => void) | null = null;
  private fallbackTimer: number | null = null;
  private revisionReadInFlight: Promise<string | null> | null = null;
  private lastRevision: string | null | undefined = undefined;
  private sessionEpoch: number | null = null;

  constructor(deps: Partial<DiagnosticsObservationDeps> = {}) {
    this.deps = { ...defaultDeps(), ...deps };
    for (const capability of DIAGNOSTICS_CAPABILITIES) {
      this.slots.set(capability, {
        observation: initialObservation(capability),
        version: 0,
        inFlight: null,
        queued: null,
        pendingRevision: undefined,
        readForRevision: undefined,
        invalidated: false,
      });
      this.listeners.set(capability, new Set());
    }
  }

  isAttached(): boolean {
    return this.attached;
  }

  subscriberCount(): number {
    return this.totalSubscribers;
  }

  getSnapshot(capability: DiagnosticsCapability): DiagnosticsObservation {
    return this.slots.get(capability)!.observation;
  }

  /**
   * True while a capability has an in-flight read, a queued follow-up or a
   * pending invalidation. `settledSpriteObservations` uses this so the
   * panel applies one complete wave instead of a partial mix.
   */
  isRefreshing(capability: DiagnosticsCapability): boolean {
    const slot = this.slots.get(capability)!;
    return slot.inFlight !== null || slot.queued !== null || slot.invalidated;
  }

  getSnapshots(): Record<DiagnosticsCapability, DiagnosticsObservation> {
    return {
      [DIAGNOSTICS_CAPABILITY.images]: this.getSnapshot(
        DIAGNOSTICS_CAPABILITY.images,
      ),
      [DIAGNOSTICS_CAPABILITY.materials]: this.getSnapshot(
        DIAGNOSTICS_CAPABILITY.materials,
      ),
      [DIAGNOSTICS_CAPABILITY.textures]: this.getSnapshot(
        DIAGNOSTICS_CAPABILITY.textures,
      ),
    };
  }

  /**
   * Subscribe to one capability. First subscriber attaches the DOM
   * scene-changed listener and the slow fallback timer; last unsubscribe
   * removes both (and cancels any queued follow-up read).
   */
  subscribe(
    capability: DiagnosticsCapability,
    listener: () => void,
  ): () => void {
    const listeners = this.listeners.get(capability)!;
    listeners.add(listener);
    this.totalSubscribers += 1;
    if (this.totalSubscribers === 1) this.attach();
    void this.runWave({ targets: [capability] });
    let active = true;
    return () => {
      if (!active) return;
      active = false;
      if (listeners.delete(listener)) {
        this.totalSubscribers -= 1;
        if (this.totalSubscribers === 0) this.detach();
      }
    };
  }

  /**
   * Explicit refresh of the subscribed capabilities (manual refresh or
   * tests). `invalidate` drops cached freshness first (event semantics);
   * `fromFallback` forces a read even when the cached revision matches.
   */
  refresh(
    opts: {
      capability?: DiagnosticsCapability;
      invalidate?: boolean;
      fromFallback?: boolean;
    } = {},
  ): Promise<void> {
    return this.runWave({
      targets: opts.capability ? [opts.capability] : undefined,
      invalidate: opts.invalidate,
      fromFallback: opts.fromFallback,
    });
  }

  /** Remove listeners/timers and clear observations (tests/teardown). */
  dispose(): void {
    this.detach();
    for (const listeners of this.listeners.values()) listeners.clear();
    this.totalSubscribers = 0;
    for (const capability of DIAGNOSTICS_CAPABILITIES) {
      const slot = this.slots.get(capability)!;
      slot.version += 1;
      slot.inFlight = null;
      slot.queued = null;
      slot.pendingRevision = undefined;
      slot.readForRevision = undefined;
      slot.invalidated = false;
      slot.observation = initialObservation(capability);
    }
    this.revisionReadInFlight = null;
    this.lastRevision = undefined;
    this.sessionEpoch = null;
  }

  private attach(): void {
    this.removeSceneListener = this.deps.addSceneChangedListener(() => {
      void this.runWave({ invalidate: true });
    });
    this.fallbackTimer = this.deps.setInterval(() => {
      void this.runWave({ fromFallback: true });
    }, this.deps.fallbackMs);
    this.attached = true;
  }

  private detach(): void {
    if (this.removeSceneListener) {
      this.removeSceneListener();
      this.removeSceneListener = null;
    }
    if (this.fallbackTimer !== null) {
      this.deps.clearInterval(this.fallbackTimer);
      this.fallbackTimer = null;
    }
    this.attached = false;
    // Cancels queued follow-up reads that have not started yet.
    for (const slot of this.slots.values()) slot.queued = null;
  }

  private subscribedCapabilities(): DiagnosticsCapability[] {
    return DIAGNOSTICS_CAPABILITIES.filter(
      (capability) => (this.listeners.get(capability)?.size ?? 0) > 0,
    );
  }

  /**
   * A module/session reconnect (connection epoch change) invalidates the
   * whole shared cache: observations from the previous connection are not
   * reused nor shown as stale data of the new session.
   */
  private syncSession(): boolean {
    const epoch = this.deps.getSessionEpoch();
    if (this.sessionEpoch === null) {
      this.sessionEpoch = epoch;
      return false;
    }
    if (epoch === this.sessionEpoch) return false;
    this.sessionEpoch = epoch;
    for (const capability of DIAGNOSTICS_CAPABILITIES) {
      const slot = this.slots.get(capability)!;
      slot.version += 1;
      slot.inFlight = null;
      slot.queued = null;
      slot.pendingRevision = undefined;
      slot.readForRevision = undefined;
      slot.invalidated = false;
      slot.observation = initialObservation(capability);
    }
    this.lastRevision = undefined;
    this.notifyAll();
    return true;
  }

  private readRevisionShared(force: boolean): Promise<string | null> {
    if (!force && this.revisionReadInFlight) {
      return this.revisionReadInFlight;
    }
    const promise = (async () => {
      try {
        return await this.deps.readRevision();
      } catch {
        return null;
      }
    })();
    this.revisionReadInFlight = promise;
    void promise.finally(() => {
      if (this.revisionReadInFlight === promise) {
        this.revisionReadInFlight = null;
      }
    });
    return promise;
  }

  private async runWave(
    opts: {
      targets?: readonly DiagnosticsCapability[];
      invalidate?: boolean;
      fromFallback?: boolean;
    } = {},
  ): Promise<void> {
    const scope = opts.targets ?? this.subscribedCapabilities();
    const activeAtStart = scope.filter(
      (capability) => (this.listeners.get(capability)?.size ?? 0) > 0,
    );
    if (activeAtStart.length === 0) return;

    this.syncSession();
    const revision = await this.readRevisionShared(opts.invalidate === true);
    // Re-check subscriptions and session after the revision await.
    if (this.syncSession()) {
      // Slots were reset; the freshly read revision may belong to the new
      // session, so continue with it to avoid an extra empty round-trip.
    }
    const active = activeAtStart.filter(
      (capability) => (this.listeners.get(capability)?.size ?? 0) > 0,
    );
    if (active.length === 0) return;

    let revisionChanged = false;
    if (revision !== null) {
      if (
        this.lastRevision !== undefined &&
        this.lastRevision !== null &&
        this.lastRevision !== revision
      ) {
        revisionChanged = true;
      }
      this.lastRevision = revision;
    }

    const reads: Promise<void>[] = [];
    for (const capability of active) {
      const slot = this.slots.get(capability)!;
      const slotRevision = slot.observation.revision;
      const slotRevisionChanged =
        revision !== null &&
        slotRevision !== null &&
        slotRevision !== revision &&
        slot.readForRevision !== revision;
      if (opts.invalidate || revisionChanged || slotRevisionChanged) {
        this.invalidateSlot(slot, revision);
      }
      const freshCache =
        !slot.invalidated &&
        slot.observation.status === "available" &&
        revision !== null &&
        slot.observation.revision === revision;
      if (opts.fromFallback || !freshCache) {
        reads.push(this.requestRead(capability, slot, revision));
      }
    }
    if (reads.length > 0) await Promise.all(reads);
  }

  private invalidateSlot(slot: Slot, revision: string | null): void {
    slot.invalidated = true;
    slot.readForRevision = revision;
    // Drop any publication from a read that started before invalidation.
    slot.version += 1;
  }

  private requestRead(
    capability: DiagnosticsCapability,
    slot: Slot,
    revision: string | null,
  ): Promise<void> {
    if (slot.inFlight) {
      if (slot.queued) {
        // A follow-up read is already scheduled; the latest batch decides
        // the revision it should be stamped with.
        slot.pendingRevision = revision;
        return slot.queued;
      }
      if (!slot.invalidated) {
        // Single-flight: a join during a non-invalidated flight shares it.
        return slot.inFlight.promise;
      }
      // Invalidated mid-flight: drop the stale result and queue exactly
      // one follow-up read after the in-flight attempt settles.
      slot.pendingRevision = revision;
      const inFlight = slot.inFlight;
      const queued: Promise<void> = inFlight.promise
        .then(
          () => undefined,
          () => undefined,
        )
        .then(() => {
          if (slot.queued !== queued) return;
          slot.queued = null;
          if (slot.inFlight) return slot.inFlight.promise.then(() => undefined);
          const nextRevision = slot.pendingRevision;
          slot.pendingRevision = undefined;
          return this.startRead(
            capability,
            slot,
            nextRevision === undefined ? revision : nextRevision,
          );
        });
      slot.queued = queued;
      return queued;
    }
    const nextRevision = slot.pendingRevision;
    slot.pendingRevision = undefined;
    return this.startRead(
      capability,
      slot,
      nextRevision === undefined ? revision : nextRevision,
    );
  }

  private startRead(
    capability: DiagnosticsCapability,
    slot: Slot,
    revision: string | null,
  ): Promise<void> {
    slot.invalidated = false;
    slot.readForRevision = revision;
    const version = ++slot.version;
    let entry: InFlightRead | null = null;
    const promise = this.deps
      .readCapability(capability)
      .catch((error): DiagnosticListResult => ({
        status: "absent",
        error: `${capability} unavailable: ${errorText(error)}`,
      }))
      .then((result) => {
        // Clear the in-flight marker before notifying: listeners that
        // check quiescence see the settled state of this capability.
        if (slot.inFlight === entry) slot.inFlight = null;
        if (slot.version !== version) return; // superseded/invalidated/reset
        slot.invalidated = false;
        slot.observation = foldObservation(
          slot.observation,
          result,
          revision,
          this.deps.now(),
          version,
        );
        this.notify(capability);
      })
      .finally(() => {
        if (slot.inFlight === entry) slot.inFlight = null;
      });
    entry = { version, promise };
    slot.inFlight = entry;
    return promise;
  }

  private notify(capability: DiagnosticsCapability): void {
    const listeners = this.listeners.get(capability);
    if (!listeners) return;
    for (const listener of [...listeners]) listener();
  }

  private notifyAll(): void {
    for (const capability of DIAGNOSTICS_CAPABILITIES) {
      this.notify(capability);
    }
  }
}

/** Shape used by surfaces that consume all three sprite diagnostics. */
export interface SpriteDiagnosticsObservations {
  images: DiagnosticsObservation;
  materials: DiagnosticsObservation;
  textures: DiagnosticsObservation;
}

/**
 * Fold the three shared capability observations into the discriminated
 * sprite result `useProblems` already consumes: first failed capability
 * (image → material → texture) decides `invalid`/`absent`, otherwise a
 * valid mapped list is `available`. Callers only pass settled
 * observations (see `settledSpriteObservations`).
 */
export function spriteIssuesResultFromObservations(
  observations: SpriteDiagnosticsObservations,
  generation: number,
): SpriteIssuesResult {
  const ordered = [
    observations.images,
    observations.materials,
    observations.textures,
  ];
  for (const observation of ordered) {
    if (observation.status === "invalid" || observation.status === "absent") {
      return {
        status: observation.status,
        error: observation.error ?? `${observation.capability} unavailable`,
        generation,
      };
    }
  }
  const observedTimes = ordered
    .map((observation) => observation.observedAt)
    .filter((time): time is number => time !== null);
  return {
    status: "available",
    issues: mapSpriteDiagnostics(
      observations.images.items,
      observations.materials.items,
      observations.textures.items,
    ),
    generation,
    observedAt:
      observedTimes.length > 0 ? Math.min(...observedTimes) : Date.now(),
  };
}

let sharedStore = new DiagnosticsObservationStore();

/** Snapshot of one capability from the process-wide shared store. */
export function getDiagnosticsObservation(
  capability: DiagnosticsCapability,
): DiagnosticsObservation {
  return sharedStore.getSnapshot(capability);
}

/** Subscribe to one capability on the process-wide shared store. */
export function subscribeDiagnostics(
  capability: DiagnosticsCapability,
  listener: () => void,
): () => void {
  return sharedStore.subscribe(capability, listener);
}

/** Current observations for the three sprite capabilities. */
export function getSpriteDiagnosticsObservations(): SpriteDiagnosticsObservations {
  return {
    images: sharedStore.getSnapshot(DIAGNOSTICS_CAPABILITY.images),
    materials: sharedStore.getSnapshot(DIAGNOSTICS_CAPABILITY.materials),
    textures: sharedStore.getSnapshot(DIAGNOSTICS_CAPABILITY.textures),
  };
}

/**
 * Observations once all three capabilities have settled (initial load or
 * final read of a wave), or null while any is still pending.
 */
export function settledSpriteObservations(): SpriteDiagnosticsObservations | null {
  const observations = getSpriteDiagnosticsObservations();
  if (
    !observations.images.settled ||
    !observations.materials.settled ||
    !observations.textures.settled
  ) {
    return null;
  }
  if (
    DIAGNOSTICS_CAPABILITIES.some((capability) =>
      sharedStore.isRefreshing(capability),
    )
  ) {
    return null;
  }
  return observations;
}

/** For tests: reset the process-wide shared store completely. */
export function __resetDiagnosticsObservationForTests(): void {
  sharedStore.dispose();
  sharedStore = new DiagnosticsObservationStore();
}
