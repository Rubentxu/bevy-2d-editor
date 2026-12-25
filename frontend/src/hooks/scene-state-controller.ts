import type {
  EditorGateway,
  SceneObservation,
} from "../services/EditorGateway";

/** One atlas frame rectangle (TASK-59), top-left origin in pixels. */
export interface AtlasRect {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** A timed marker inside a clip (TASK-60): playback crossing `elapsed_ms`
 * fires it to logic (`sensor.animation_marker`). */
export interface AnimationMarker {
  name: string;
  elapsed_ms: number;
}

/** Named animation clip over a regular atlas (TASK-59). */
export interface AnimationClip {
  name: string;
  atlas?: string;
  frames: AtlasRect[];
  frame_duration_ms: number;
  loop: boolean;
  /** Timed markers (TASK-60/66); absent or empty in inherited scenes. */
  markers?: AnimationMarker[];
}

export interface SceneDocument {
  version: string;
  scene_id: string;
  name: string;
  entities: Array<{
    id: string;
    name: string;
    parent?: string;
    components: Array<{ type_id: string; values: any }>;
  }>;
  /** Scene-level animation clips (optional `animation_clips` key). */
  animation_clips?: AnimationClip[];
  /** TASK-218: persisted Rig Studio state (optional `rig_studio` key). */
  rig_studio?: Record<string, unknown> | null;
}

export interface DispatchResult {
  inverse?: any;
  snapshot?: SceneDocument;
  error?: string;
  /** Same-observation revision of `snapshot` (TASK-428); `null` when
   * explicitly unknown — see `EditorGateway.dispatchCommand`. */
  revision?: string | null;
}

export interface SceneStateCallbacks {
  onScene(document: SceneDocument | null): void;
  onError(message: string | null): void;
}

/** Parse a Rust revision token `"{counter}:{scene_id}"` (TASK-53). */
export function parseRevisionToken(
  token: string,
): { counter: number; sceneId: string } | null {
  const sep = token.indexOf(":");
  if (sep < 0) return null;
  const counter = Number(token.slice(0, sep));
  if (!Number.isFinite(counter)) return null;
  return { counter, sceneId: token.slice(sep + 1) };
}

/**
 * Compare two revision tokens of the SAME scene: negative when `a`
 * predates `b`. Returns `null` when the tokens belong to different
 * scenes (or do not parse) — cross-scene counters reset, so only
 * token equality/inequality is meaningful there.
 */
export function compareRevisionTokens(a: string, b: string): number | null {
  const pa = parseRevisionToken(a);
  const pb = parseRevisionToken(b);
  if (pa === null || pb === null) return null;
  if (pa.sceneId !== pb.sceneId) return null;
  return pa.counter - pb.counter;
}

const OBSERVE_ATTEMPTS = 3;

/**
 * Framework-free core of `useSceneState` (TASK-428): owns the
 * published (document, revision) pair and every ordering rule
 * around it, so the behavior is deterministic under a controlled
 * gateway in Node proofs — same code path the React hook drives.
 *
 * Invariants:
 * - A document is only published together with the revision of the
 *   SAME observation (`gateway.observeSceneSnapshot` bracket, or
 *   the gateway's same-turn capture for dispatch snapshots). A
 *   snapshot is NEVER attributed to a revision read separately.
 * - `unstable` observations (scene moving across every attempt)
 *   publish nothing: the previous coherent pair stays, and the
 *   next scene-changed/focus/poll check converges (TASK-53
 *   recovery). Unknown-revision dispatch snapshots publish with
 *   an explicitly unknown (`null`) revision, which forces the
 *   next check to refetch unconditionally.
 * - A known revision older than the published one (same scene)
 *   never replaces it: out-of-order completions cannot regress
 *   the pair.
 * - No `setTimeout(0)`: the scene-changed handler coalesces
 *   synchronously while a hook dispatch is in flight (the bridge
 *   emits synchronously inside the dispatch call, before this
 *   controller publishes) and re-checks only after that publish
 *   has landed synchronously.
 * - After `unmount()`, nothing publishes and in-flight work
 *   abandons its result.
 */
export class SceneStateController {
  private readonly gateway: EditorGateway;
  private readonly callbacks: SceneStateCallbacks;
  private lastRevision: string | null = null;
  private fetchInFlight = false;
  private fetchPending = false;
  private dispatchInFlight = false;
  private sceneChangedDuringDispatch = false;
  private dispatchQueue: Promise<unknown> = Promise.resolve();
  private mounted = true;

  constructor(gateway: EditorGateway, callbacks: SceneStateCallbacks) {
    this.gateway = gateway;
    this.callbacks = callbacks;
  }

  mount(): void {
    this.mounted = true;
  }

  unmount(): void {
    this.mounted = false;
  }

  /** Published revision token (`null` = unknown/unpublished). */
  getLastRevision(): string | null {
    return this.lastRevision;
  }

  private publish(
    document: SceneDocument | null,
    revision: string | null,
  ): void {
    if (!this.mounted) return;
    if (revision !== null && this.lastRevision !== null) {
      const cmp = compareRevisionTokens(revision, this.lastRevision);
      if (cmp !== null && cmp < 0) {
        // Out-of-order completion carrying an older observation:
        // keep the current coherent pair.
        return;
      }
    }
    this.callbacks.onScene(document);
    this.lastRevision = revision;
    this.callbacks.onError(null);
  }

  /** Fetch one coherent observation and publish it (coalesced). */
  async fetchSnapshot(): Promise<void> {
    if (this.fetchInFlight) {
      this.fetchPending = true;
      return;
    }
    this.fetchInFlight = true;
    try {
      do {
        this.fetchPending = false;
        const observation: SceneObservation =
          await this.gateway.observeSceneSnapshot(OBSERVE_ATTEMPTS);
        if (!this.mounted) break;
        if (observation.status === "ok") {
          this.publish(
            (observation.snapshot as SceneDocument | null) ?? null,
            observation.revision,
          );
        } else if (observation.status === "error") {
          this.callbacks.onError(observation.error);
        }
        // "unstable": publish nothing — the previous coherent pair
        // stays current-labelled; the next revision check (event,
        // focus, degraded poll) refetches once the scene settles.
      } while (this.fetchPending && this.mounted);
    } catch (e) {
      if (this.mounted) {
        this.callbacks.onError(e instanceof Error ? e.message : String(e));
      }
    } finally {
      this.fetchInFlight = false;
    }
  }

  /** Explicit refresh: always fetches a fresh observation. */
  async refresh(): Promise<void> {
    await this.fetchSnapshot();
  }

  /** Fetch only when the revision token moved (or is unknown). */
  async checkRevision(): Promise<void> {
    if (!this.mounted) return;
    try {
      const rev = await this.gateway.getSceneRevision();
      if (!this.mounted) return;
      if (
        rev === null ||
        this.lastRevision === null ||
        rev !== this.lastRevision
      ) {
        await this.fetchSnapshot();
      }
    } catch (e) {
      if (this.mounted) {
        this.callbacks.onError(e instanceof Error ? e.message : String(e));
      }
    }
  }

  /**
   * Synchronous scene-changed notification from the bridge. While
   * a hook dispatch is in flight the matching publish has not
   * landed yet, so the check is coalesced and runs right after it
   * (see `dispatch`) — no macrotask deferral. Outside a dispatch
   * the mutation already completed inside the bridge call, so the
   * revision check is safe to start immediately.
   */
  onSceneChangedEvent(): void {
    if (!this.mounted) return;
    if (this.dispatchInFlight) {
      this.sceneChangedDuringDispatch = true;
      return;
    }
    void this.checkRevision();
  }

  /**
   * Apply a command through the gateway and publish its embedded
   * snapshot with the gateway-captured same-observation revision.
   * Dispatches are serialized: a second dispatch never starts
   * until the first has published, so completions cannot arrive
   * out of order.
   */
  dispatch(envelope: object): Promise<DispatchResult> {
    const run = this.dispatchQueue.then(() => this.dispatchNow(envelope));
    this.dispatchQueue = run.then(
      () => undefined,
      () => undefined,
    );
    return run;
  }

  private async dispatchNow(envelope: object): Promise<DispatchResult> {
    // Set synchronously BEFORE the bridge call: the engine-bridge
    // wrappers emit SCENE_CHANGED_EVENT synchronously inside
    // `dispatch_command`, and the handler must see the flag up.
    this.dispatchInFlight = true;
    try {
      const parsed = await this.gateway.dispatchCommand(envelope);
      if (parsed.snapshot) {
        const document = parsed.snapshot as SceneDocument;
        const revision = parsed.revision ?? null;
        if (revision !== null) {
          this.publish(document, revision);
        } else if (this.mounted) {
          // Explicit unknown-revision fallback: publish the real
          // post-dispatch document labelled unknown, never under
          // a guessed revision. `lastRevision = null` makes the
          // next revision check refetch a coherent pair.
          this.callbacks.onScene(document);
          this.lastRevision = null;
          this.callbacks.onError(null);
        }
      }
      return {
        inverse: parsed.inverse,
        snapshot: parsed.snapshot as SceneDocument | undefined,
        error: parsed.error,
        revision: parsed.revision,
      };
    } catch (e) {
      // Typed channel: callers consume `error` (TASK-340 — no
      // console-only failures on scene routes).
      return { error: String(e) };
    } finally {
      this.dispatchInFlight = false;
      if (this.sceneChangedDuringDispatch) {
        this.sceneChangedDuringDispatch = false;
        if (this.mounted) {
          // The publish above already landed synchronously, so
          // this check compares against the current token — the
          // ordering `setTimeout(0)` used to buy, without a timer.
          void this.checkRevision();
        }
      }
    }
  }
}
