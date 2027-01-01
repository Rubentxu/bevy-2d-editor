import type {
  CustodyStatus,
  DispatchResult as GatewayDispatchResult,
  EditorGateway,
  RestoreCustodyResult,
  SceneObservation,
} from "../services/EditorGateway";
import {
  CUSTODY_PENDING_CODE,
  MALFORMED_DISPATCH_RESULT_CODE,
  isExportUnavailableError,
  validateDispatchResultShape,
} from "../services/EditorGateway";

export type { CustodyStatus, RestoreCustodyResult };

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
  /** Per-frame exposures in ms (TASK-822/E3-01); absent = uniform
   * `frame_duration_ms` for every frame (legacy clips). */
  frame_durations_ms?: number[];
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
  /** Cause code (TASK-442): Rust `ErrorCode` string, the gateway's
   * `export_not_available` for a missing dispatch binding, or absent
   * for legacy plain-text failures. See `EditorGateway.DispatchResult`. */
  code?: string;
  /** Same-observation revision of `snapshot` (TASK-428); `null` when
   * explicitly unknown — see `EditorGateway.dispatchCommand`. */
  revision?: string | null;
}

export interface SceneStateCallbacks {
  onScene(document: SceneDocument | null): void;
  onError(message: string | null): void;
  /** TASK-505: pending-custody transitions (delivered once per
   * distinct status; bridges without the custody export never fire). */
  onCustody?(status: CustodyStatus): void;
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
 *   recovery). TASK-462 `contended` observations (session lock
 *   busy or absent) likewise publish nothing — the last known
 *   document is retained and a warning is surfaced once — while
 *   a genuinely unfocused scene still arrives as an `ok` empty
 *   pair and IS published. Unknown-revision dispatch snapshots
 *   publish with an explicitly unknown (`null`) revision, which
 *   forces the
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
 * - TASK-505: a known pending detached custody blocks new edits
 *   (`custody_pending`, command never reaches the core) until the
 *   explicit `restorePendingCustody()` lands it — without repeating
 *   the producing command — and refetches the observation so the
 *   published document is the restored one. A refused restore
 *   retains the pending origin/history; custody state is observable
 *   via `getCustodyStatus()`/`onCustody`.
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
  /** Last error key actually delivered to `onError` (TASK-442).
   * The degraded poll re-observes on a fixed cadence; an unchanged
   * failure must be surfaced once, not re-emitted every tick. */
  private lastSurfacedErrorKey: string | null = null;
  /** TASK-505: last known pending-custody state. Defaults to clear
   * for legacy bridges without the custody export (their dispatch
   * lane is unguarded, exactly as before); a KNOWN pending state
   * blocks new edits until an explicit restore lands. */
  private custody: CustodyStatus = { status: "clear" };
  private lastCustodyKey: string | null = null;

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

  /** TASK-505: last known pending-custody state (gateway-observed). */
  getCustodyStatus(): CustodyStatus {
    return this.custody;
  }

  /** TASK-505: whether editing is currently blocked by pending custody. */
  isCustodyPending(): boolean {
    return this.custody.status === "pending";
  }

  private custodyKey(status: CustodyStatus): string {
    return status.status === "pending"
      ? `pending\n${status.originPath ?? ""}\n${status.sceneId ?? ""}\n${status.revision}`
      : "clear";
  }

  private setCustody(status: CustodyStatus): void {
    this.custody = status;
    const key = this.custodyKey(status);
    if (key === this.lastCustodyKey) return;
    this.lastCustodyKey = key;
    this.callbacks.onCustody?.(status);
  }

  /**
   * TASK-505: probe the core custody status and remember it
   * (notifying `onCustody` once per distinct state). A failed probe
   * (export unavailable / unreadable answer) retains the last known
   * state — unknown is never rewritten as a fabricated clear; on a
   * legacy bridge the default clear simply never changes.
   */
  async syncCustodyStatus(): Promise<CustodyStatus> {
    try {
      const result = await this.gateway.getPendingCustodyStatus();
      if (result.ok && this.mounted) {
        this.setCustody(result.value);
      }
    } catch {
      // The gateway contract returns ReadResult errors instead of
      // throwing; a throwing gateway keeps the last known state.
    }
    return this.custody;
  }

  /**
   * TASK-505: explicit custody recovery. NEVER repeats the command
   * that produced the custodied focus — it only lands it through
   * the gateway. On an effective landing the observation is
   * refetched through the existing coherent lane, so the published
   * document is the RESTORED one (never the pre-custody one); when
   * the origin is not the focused scene, the published view stays
   * the focused scene's. On `clear` nothing publishes. On failure
   * custody is retained (re-probed, origin preserved), the cause is
   * surfaced once, and the caller may retry the RESTORE later.
   */
  async restorePendingCustody(): Promise<RestoreCustodyResult> {
    const result = await this.gateway.restorePendingCustody();
    if (result.custody === "restored") {
      this.setCustody({ status: "clear" });
      if (this.mounted) {
        await this.fetchSnapshot();
      }
    } else if (result.custody === "clear") {
      this.setCustody({ status: "clear" });
    } else {
      await this.syncCustodyStatus();
      if (this.mounted) {
        this.surfaceError(
          result.error ?? "pending custody restore failed",
          result.code,
        );
      }
    }
    return result;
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
    this.clearSurfacedError();
  }

  /**
   * TASK-442 error surfacing contract for polled observations:
   * an unchanged failure (same code+message) is delivered to
   * `onError` ONCE; later poll ticks with the identical result
   * stay silent while the cheap revision probe keeps running, so
   * recovery is still detected on the first tick after the cause
   * clears. A changed cause surfaces again; the next successful
   * publish clears the surfaced error exactly once.
   */
  private surfaceError(message: string, code?: string): void {
    const key = `${code ?? ""}\n${message}`;
    if (key === this.lastSurfacedErrorKey) return;
    this.lastSurfacedErrorKey = key;
    this.callbacks.onError(message);
  }

  private clearSurfacedError(): void {
    if (this.lastSurfacedErrorKey === null) return;
    this.lastSurfacedErrorKey = null;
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
          this.surfaceError(observation.error, observation.code);
        } else if (observation.status === "contended") {
          // TASK-462: the session could not be read (lock busy or
          // absent) — nothing was observed, so nothing publishes:
          // the last known document stays on screen with a warning
          // surfaced once (the TASK-442 dedupe). Never publish the
          // empty pair here: that state means "unread", not
          // "no scene". The next successful observation clears
          // the warning and publishes its own coherent pair.
          this.surfaceError(
            observation.access === "absent"
              ? "no editor session installed — keeping the last known document"
              : "editor session busy — keeping the last known document",
            observation.access === "absent"
              ? "session_absent"
              : "session_contended",
          );
        }
        // "unstable": publish nothing — the previous coherent pair
        // stays current-labelled; the next revision check (event,
        // focus, degraded poll) refetches once the scene settles.
      } while (this.fetchPending && this.mounted);
    } catch (e) {
      if (this.mounted) {
        this.surfaceError(e instanceof Error ? e.message : String(e));
      }
    } finally {
      this.fetchInFlight = false;
    }
  }

  /** Explicit refresh: always fetches a fresh observation. */
  async refresh(): Promise<void> {
    await this.fetchSnapshot();
  }

  /**
   * Fetch only when the revision token moved (or is unknown) —
   * or while a surfaced error is outstanding (TASK-482): after
   * a `contended` gap the session can recover WITHOUT any
   * mutation, so the scalar token returns unchanged and a
   * token-only check would leave the busy warning on the
   * retained document forever. The healthy path (no error,
   * token equal) stays scalar-only — no observation is read,
   * nothing is cloned. A still-failing session re-surfaces
   * nothing (TASK-442 dedupe) and publishes nothing; a stale
   * (observation, token) pair is rejected by `publish` and
   * does not clear the warning.
   */
  async checkRevision(): Promise<void> {
    if (!this.mounted) return;
    // TASK-505: keep the observable custody state current on every
    // revision check (event/focus/poll lane), without acting on it:
    // recovery stays the explicit `restorePendingCustody()`.
    await this.syncCustodyStatus();
    if (!this.mounted) return;
    try {
      const rev = await this.gateway.getSceneRevision();
      if (!this.mounted) return;
      if (
        rev === null ||
        this.lastRevision === null ||
        this.lastSurfacedErrorKey !== null ||
        rev !== this.lastRevision
      ) {
        await this.fetchSnapshot();
      }
    } catch (e) {
      if (this.mounted) {
        this.surfaceError(e instanceof Error ? e.message : String(e));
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

  /**
   * TASK-729: the ONE entity-mutation lane shared by the GUI
   * handlers and the WebMCP adapter. The intention is enqueued as
   * a single unit behind every other dispatch (observe → build →
   * dispatch → verify cannot interleave with a sibling dispatch),
   * then applied through `applyEntityMutation` over a lane whose
   * dispatch step is this controller's own custody-probed,
   * snapshot-publishing core — so a GUI mutation publishes exactly
   * as `dispatch()` always has, while construction and effect
   * confirmation come from the one shared service. Authorship and
   * presentation (toast vs tool envelope, selection writes) stay
   * with the caller.
   */
  dispatchEntityMutation(
    intent: EntityMutationIntent,
    authorship: EntityMutationAuthorship,
  ): Promise<EntityMutationApplication> {
    const run = this.dispatchQueue.then(() =>
      this.dispatchEntityMutationNow(intent, authorship),
    );
    this.dispatchQueue = run.then(
      () => undefined,
      () => undefined,
    );
    return run;
  }

  private async dispatchEntityMutationNow(
    intent: EntityMutationIntent,
    authorship: EntityMutationAuthorship,
  ): Promise<EntityMutationApplication> {
    // Flag up BEFORE the pre-dispatch observation: a bridge
    // scene-changed emit during the flight coalesces exactly as
    // it does during a plain dispatch. `dispatchCore` re-asserts
    // the flag and clears it (with the coalesced re-check) in its
    // own finally; the outer finally only mops up the early-bail
    // paths (observation failure) that never reached the core.
    this.dispatchInFlight = true;
    try {
      return await applyEntityMutation(
        {
          observeSceneSnapshot: (maxAttempts) =>
            this.gateway.observeSceneSnapshot(maxAttempts),
          // The shared builder only ever emits object envelopes;
          // the cast is the lane's only seam to `object`.
          dispatchCommand: (envelope) => this.dispatchCore(envelope as object),
        },
        intent,
        authorship,
      );
    } catch (e) {
      // `dispatchCore` never throws (typed error results) and the
      // verifiers are pure; the only throwing step left is the
      // observation read. Report it on the observation lane — the
      // command did not run — never as a swallowed success.
      return {
        status: "observation_failed",
        observation: {
          status: "error",
          error: e instanceof Error ? e.message : String(e),
        },
      };
    } finally {
      if (this.dispatchInFlight) {
        this.dispatchInFlight = false;
        if (this.sceneChangedDuringDispatch) {
          this.sceneChangedDuringDispatch = false;
          if (this.mounted) {
            void this.checkRevision();
          }
        }
      }
    }
  }

  private async dispatchNow(envelope: object): Promise<DispatchResult> {
    return this.dispatchCore(envelope);
  }

  private async dispatchCore(envelope: object): Promise<DispatchResult> {
    // Set synchronously BEFORE the bridge call: the engine-bridge
    // wrappers emit SCENE_CHANGED_EVENT synchronously inside
    // `dispatch_command`, and the handler must see the flag up.
    this.dispatchInFlight = true;
    try {
      // TASK-505: editing is blocked ONLY while custody is pending.
      // Probe first; a known pending custody refuses BEFORE the
      // command reaches the core (it did not run — retrying it after
      // restore is no repeat). A failed probe (legacy bridge without
      // the export) keeps the pre-existing unguarded lane.
      await this.syncCustodyStatus();
      if (this.custody.status === "pending") {
        return {
          error: custodyPendingCause(this.custody),
          code: CUSTODY_PENDING_CODE,
        };
      }
      const parsed = await this.gateway.dispatchCommand(envelope);
      // TASK-508: never publish (or hand back as success) a result
      // whose FORM is malformed, whichever gateway produced it —
      // the real gateway already rejects these at its frontier;
      // this gate covers injected/stub gateways on the same
      // controller lane. The cause stays typed and explicit.
      const shape = validateDispatchResultShape(parsed);
      if (!shape.ok) {
        return {
          error: `malformed dispatch result: ${shape.cause}`,
          code: MALFORMED_DISPATCH_RESULT_CODE,
        };
      }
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
          this.clearSurfacedError();
        }
      }
      return {
        inverse: parsed.inverse,
        snapshot: parsed.snapshot as SceneDocument | undefined,
        error: parsed.error,
        code: parsed.code,
        revision: parsed.revision,
      };
    } catch (e) {
      // Typed channel: callers consume `error` (TASK-340 — no
      // console-only failures on scene routes).
      return { error: e instanceof Error ? e.message : String(e) };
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

// ── TASK-442: Add Component outcome verification ─────────────────────

/** A component verified present in a document, with its field values. */
export interface VerifiedComponent {
  typeId: string;
  /** Materialized field values (schema defaults applied by the core). */
  values: Record<string, unknown>;
  fieldNames: string[];
}

/**
 * Outcome of verifying an Add Component mutation against the
 * DOCUMENT (TASK-442 AC2). `ok` requires all three: the dispatch
 * reported no error, the returned document contains the entity,
 * and that entity carries the component with materialized field
 * values (plus every caller-requested field present AND equal to
 * the requested value, TASK-460). "No exception" alone is never
 * success. `unavailable` separates the capability lane (dispatch
 * binding absent — nothing was attempted) from a failed mutation
 * (the core rejected or did not materialize the add).
 */
export type AddComponentOutcome =
  | { ok: true; component: VerifiedComponent }
  | { ok: false; unavailable: boolean; cause: string };

function isPlainObject(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

/**
 * JSON deep equality for requested-vs-returned field values
 * (TASK-460). Normalization agreed with the Rust contract: the
 * core stores AddComponent `values` verbatim (clone in
 * `editor_bevy::processor` / `editor_model::asset_operation_log`
 * apply) and only INSERTS schema defaults (non-null
 * `FieldDef.default`) and Sprite2D material keys for ABSENT keys
 * (`materialize_schema_defaults`, `ensure_sprite_material_fields`)
 * — it never overwrites, coerces, or drops a present value. So a
 * requested field that survives into the returned document must
 * be deep-equal as JSON: numbers by value (1 == 1.0), object key
 * order irrelevant, no type coercion ("1" != 1), array order
 * significant, nested objects exact (the core materializes no
 * nested keys). Keys materialized beyond the request are never
 * passed in here — callers compare only requested fields.
 * `undefined`-valued entries in the expected object are ignored,
 * mirroring JSON dispatch (they cannot cross the wire).
 */
function jsonValueEqual(expected: unknown, actual: unknown): boolean {
  if (expected === actual) return true;
  if (Array.isArray(expected) || Array.isArray(actual)) {
    return (
      Array.isArray(expected) &&
      Array.isArray(actual) &&
      expected.length === actual.length &&
      expected.every((item, i) => jsonValueEqual(item, actual[i]))
    );
  }
  if (isPlainObject(expected) && isPlainObject(actual)) {
    const expectedKeys = Object.keys(expected).filter(
      (k) => expected[k] !== undefined,
    );
    if (expectedKeys.length !== Object.keys(actual).length) return false;
    return expectedKeys.every(
      (k) => k in actual && jsonValueEqual(expected[k], actual[k]),
    );
  }
  return false;
}

/** Compact JSON rendering of a field value for failure causes. */
function formatJsonValue(value: unknown): string {
  let text: string;
  try {
    text = JSON.stringify(value) ?? String(value);
  } catch {
    text = String(value);
  }
  return text.length > 80 ? `${text.slice(0, 77)}...` : text;
}

/**
 * Find `typeId` on the entity identified by `idKey`/`entityId` in an
 * arbitrary parsed document (scene documents key entities by `id`;
 * scene-asset documents by `local_id`). Every requested field must
 * be present with an equal JSON value (TASK-460; see
 * `jsonValueEqual` for the normalization agreed with the core).
 * Returns the verification failure cause, or the verified component.
 */
export function verifyComponentInDocument(
  document: unknown,
  entityId: string,
  typeId: string,
  options?: {
    idKey?: string;
    requestedValues?: Record<string, unknown>;
  },
): AddComponentOutcome {
  const idKey = options?.idKey ?? "id";
  if (!isPlainObject(document) || !Array.isArray(document.entities)) {
    return {
      ok: false,
      unavailable: false,
      cause:
        "dispatch reported success but returned no document snapshot; " +
        `component "${typeId}" on entity "${entityId}" was not verified`,
    };
  }
  const entity = document.entities.find(
    (e): e is Record<string, unknown> =>
      isPlainObject(e) && e[idKey] === entityId,
  );
  if (entity === undefined) {
    return {
      ok: false,
      unavailable: false,
      cause: `entity "${entityId}" is not present in the returned document; component "${typeId}" was not verified`,
    };
  }
  const components = Array.isArray(entity.components) ? entity.components : [];
  const component = components.find(
    (c): c is Record<string, unknown> =>
      isPlainObject(c) && c.type_id === typeId,
  );
  if (component === undefined) {
    return {
      ok: false,
      unavailable: false,
      cause: `component "${typeId}" is not present on entity "${entityId}" in the returned document`,
    };
  }
  // TASK-460: compare requested VALUES, not only key presence.
  // `undefined` requested entries request nothing (they cannot
  // cross JSON dispatch). Extra returned keys (schema defaults /
  // Sprite2D material keys the core inserted for absent fields)
  // are never compared — only requested fields are.
  const requestedEntries = Object.entries(
    options?.requestedValues ?? {},
  ).filter(([, v]) => v !== undefined);
  const values: unknown = component.values;
  if (values === null && requestedEntries.length === 0) {
    // A valid fieldless type may carry `null` values (nothing was
    // requested and nothing needed materializing); the component
    // entry itself is the verified evidence.
    return {
      ok: true,
      component: { typeId, values: {}, fieldNames: [] },
    };
  }
  if (!isPlainObject(values)) {
    return {
      ok: false,
      unavailable: false,
      cause: `component "${typeId}" on entity "${entityId}" carries no materialized field values in the returned document`,
    };
  }
  const missing = requestedEntries
    .filter(([k]) => !(k in values))
    .map(([k]) => k);
  if (missing.length > 0) {
    return {
      ok: false,
      unavailable: false,
      cause: `component "${typeId}" on entity "${entityId}" is missing requested field(s) ${missing.join(", ")} in the returned document`,
    };
  }
  const mismatch = requestedEntries.find(
    ([k, expected]) => !jsonValueEqual(expected, values[k]),
  );
  if (mismatch !== undefined) {
    const [field, expected] = mismatch;
    return {
      ok: false,
      unavailable: false,
      cause:
        `component "${typeId}" on entity "${entityId}" field "${field}" ` +
        `differs from the requested value ` +
        `(requested ${formatJsonValue(expected)}, returned ${formatJsonValue(values[field])}) ` +
        `in the returned document`,
    };
  }
  return {
    ok: true,
    component: {
      typeId,
      values,
      fieldNames: Object.keys(values),
    },
  };
}

/**
 * Verify a scene `AddComponent` dispatch result (TASK-442 AC2):
 * an `error` result keeps its cause verbatim (classified
 * unavailable only for the missing-binding lane); a no-error
 * result is success ONLY when the returned snapshot document
 * verifies per `verifyComponentInDocument`.
 */
export function verifyAddComponentOutcome(
  result: DispatchResult,
  entityId: string,
  typeId: string,
  requestedValues?: Record<string, unknown>,
): AddComponentOutcome {
  if (result.error !== undefined && result.error !== "") {
    return {
      ok: false,
      unavailable: isExportUnavailableError(result.error, result.code),
      cause: result.error,
    };
  }
  if (result.snapshot === undefined) {
    return {
      ok: false,
      unavailable: false,
      cause:
        "dispatch reported success but returned no document snapshot; " +
        `component "${typeId}" on entity "${entityId}" was not verified`,
    };
  }
  return verifyComponentInDocument(result.snapshot, entityId, typeId, {
    requestedValues,
  });
}

// ── TASK-472: entity create/delete outcome verification ─────────────

/**
 * Outcome of verifying an entity mutation against the returned
 * DOCUMENT (TASK-472, same contract as TASK-442 for Add
 * Component): `ok` requires no dispatch error AND the post-state
 * the command promised — a created entity present, a deleted
 * entity (or every batch id) absent. A no-error reply whose
 * snapshot lacks that post-state is a rejection, never success:
 * callers must leave selection (and, for creates, focus) intact.
 */
export type EntityMutationOutcome =
  { ok: true } | { ok: false; unavailable: boolean; cause: string };

/** Entity ids in an arbitrary parsed document, or null when the
 * document carries no usable `entities` array. */
function entityIdsInDocument(document: unknown): Set<string> | null {
  if (!isPlainObject(document) || !Array.isArray(document.entities)) {
    return null;
  }
  const ids = new Set<string>();
  for (const entity of document.entities) {
    if (isPlainObject(entity) && typeof entity.id === "string") {
      ids.add(entity.id);
    }
  }
  return ids;
}

function entityMutationErrorOutcome(
  result: DispatchResult,
): EntityMutationOutcome | null {
  if (result.error !== undefined && result.error !== "") {
    return {
      ok: false,
      unavailable: isExportUnavailableError(result.error, result.code),
      cause: result.error,
    };
  }
  return null;
}

/** Verify a `CreateEntity` dispatch: the new id must be present
 * in the returned document snapshot. */
export function verifyCreateEntityOutcome(
  result: DispatchResult,
  entityId: string,
): EntityMutationOutcome {
  const errorOutcome = entityMutationErrorOutcome(result);
  if (errorOutcome !== null) return errorOutcome;
  const ids = entityIdsInDocument(result.snapshot);
  if (ids === null) {
    return {
      ok: false,
      unavailable: false,
      cause:
        "dispatch reported success but returned no document snapshot; " +
        `entity "${entityId}" was not verified`,
    };
  }
  if (!ids.has(entityId)) {
    return {
      ok: false,
      unavailable: false,
      cause: `entity "${entityId}" is not present in the returned document`,
    };
  }
  return { ok: true };
}

/** Verify `DeleteEntity` / batch deletes: every requested id must
 * be absent from the returned document snapshot. */
export function verifyDeleteEntitiesOutcome(
  result: DispatchResult,
  entityIds: Iterable<string>,
): EntityMutationOutcome {
  const errorOutcome = entityMutationErrorOutcome(result);
  if (errorOutcome !== null) return errorOutcome;
  const requested = [...new Set(entityIds)];
  const ids = entityIdsInDocument(result.snapshot);
  if (ids === null) {
    return {
      ok: false,
      unavailable: false,
      cause:
        "dispatch reported success but returned no document snapshot; " +
        `deleted entities (${requested.join(", ")}) were not verified`,
    };
  }
  const stillPresent = requested.filter((id) => ids.has(id));
  if (stillPresent.length > 0) {
    return {
      ok: false,
      unavailable: false,
      cause: `entities ${stillPresent
        .map((id) => `"${id}"`)
        .join(", ")} still present in the returned document`,
    };
  }
  return { ok: true };
}

// ── TASK-508: dispatch effect confirmation (shared port) ──────────────

/**
 * Pre-dispatch observation a caller captured before dispatching
 * (the WebMCP adapter's coherent `observeSceneSnapshot` pair):
 * lets a verifier tell a confirmed mutation apart from a
 * legitimate no-op (requested state already held, revision did
 * not advance) and from an indeterminate result (effect cannot
 * be attributed to this dispatch). Optional — without a
 * `before`, the TASK-442/472 rule applies: the postcondition in
 * the returned snapshot confirms, its absence does not.
 */
export interface DispatchBeforeObservation {
  snapshot: unknown;
  revision: string | null;
}

/**
 * Outcome of confirming a dispatch's requested EFFECT against
 * its own returned snapshot (TASK-508, same postcondition
 * pattern as TASK-442/472, extended to rename/update/remove and
 * to the no-op/indeterminate distinction AC2 requires):
 * - `confirmed`: no error, well-formed result, postcondition
 *   holds in the snapshot (and was not already satisfied before
 *   dispatch, or the revision advancing proves this dispatch
 *   applied it).
 * - `no_op`: postcondition holds but already held before, with
 *   the revision unchanged — a legitimate no-op, distinct from
 *   confirmed success.
 * - `unconfirmed`: well-formed no-error result whose snapshot
 *   does NOT carry the requested effect (sin efecto).
 * - `indeterminate`: the effect cannot be attributed (already
 *   satisfied before with an unknown/unadvanced revision, or
 *   not determinable before dispatch).
 * - `malformed`: the result form itself is invalid (see
 *   `validateDispatchResultShape`).
 * - `error`: the dispatch reported an error (cause verbatim;
 *   `unavailable` only for the missing-binding lane).
 * None of `no_op`/`unconfirmed`/`indeterminate`/`malformed`/
 * `error` may be published as success.
 */
export type DispatchEffectOutcome =
  | { kind: "confirmed" }
  | { kind: "no_op"; cause: string }
  | { kind: "unconfirmed"; cause: string }
  | { kind: "indeterminate"; cause: string }
  | { kind: "malformed"; cause: string }
  | { kind: "error"; unavailable: boolean; cause: string; code?: string };

/** Entity record in an arbitrary parsed document, or undefined. */
function entityRecordInDocument(
  document: unknown,
  entityId: string,
): Record<string, unknown> | undefined {
  if (!isPlainObject(document) || !Array.isArray(document.entities)) {
    return undefined;
  }
  return document.entities.find(
    (e): e is Record<string, unknown> => isPlainObject(e) && e.id === entityId,
  );
}

/** Component record on an entity record, by `type_id`. */
function componentRecord(
  entity: Record<string, unknown> | undefined,
  typeId: string,
): Record<string, unknown> | undefined {
  if (entity === undefined || !Array.isArray(entity.components)) {
    return undefined;
  }
  return entity.components.find(
    (c): c is Record<string, unknown> =>
      isPlainObject(c) && c.type_id === typeId,
  );
}

/** Resolve a dotted field path inside component `values`. */
function resolveFieldPath(
  values: unknown,
  fieldPath: string,
): { found: boolean; value?: unknown } {
  let current: unknown = values;
  for (const segment of fieldPath.split(".")) {
    if (!isPlainObject(current) || !(segment in current)) {
      return { found: false };
    }
    current = current[segment];
  }
  return { found: true, value: current };
}

type RevisionMovement = "advanced" | "unchanged" | "unknown";

/** Did the result revision advance over the pre-dispatch one? */
function revisionMovement(
  beforeRevision: string | null,
  resultRevision: string | null | undefined,
): RevisionMovement {
  if (beforeRevision === null || resultRevision == null) return "unknown";
  const cmp = compareRevisionTokens(resultRevision, beforeRevision);
  if (cmp === null) return "unknown";
  return cmp > 0 ? "advanced" : "unchanged";
}

/**
 * Shared pre-dispatch checks for the TASK-508 verifiers: result
 * form first (malformed beats everything — a result that cannot
 * be read cannot confirm anything), then the error lane.
 */
function effectPrecheck(
  result: DispatchResult,
):
  | { ok: true; snapshot: unknown }
  | { ok: false; outcome: DispatchEffectOutcome } {
  const shape = validateDispatchResultShape(result);
  if (!shape.ok) {
    return {
      ok: false,
      outcome: {
        kind: "malformed",
        cause: `malformed dispatch result: ${shape.cause}`,
      },
    };
  }
  if (result.error !== undefined && result.error !== "") {
    return {
      ok: false,
      outcome: {
        kind: "error",
        unavailable: isExportUnavailableError(result.error, result.code),
        cause: result.error,
        ...(result.code !== undefined ? { code: result.code } : {}),
      },
    };
  }
  return { ok: true, snapshot: result.snapshot };
}

/**
 * Classify a satisfied postcondition against the optional
 * pre-dispatch observation (see `DispatchEffectOutcome`).
 * `beforeSatisfied`: true/false when determinable from `before`,
 * null when it is not (entity absent there, doc unusable).
 */
function classifySatisfied(args: {
  label: string;
  beforeSatisfied: boolean | null;
  before: DispatchBeforeObservation | undefined;
  resultRevision: string | null | undefined;
  /**
   * When the postcondition already held before AND the revision
   * advanced: "confirmed" (rename/update lanes, where applying
   * the already-satisfied state is a real recorded mutation), or
   * "indeterminate" (create/delete/add lanes, where a correct
   * core would have REJECTED the pre-satisfied operation — the
   * advance must then be a foreign mutation).
   */
  preSatisfiedAdvanced?: "confirmed" | "indeterminate";
}): DispatchEffectOutcome {
  if (args.before === undefined || args.beforeSatisfied === false) {
    return { kind: "confirmed" };
  }
  const movement = revisionMovement(args.before.revision, args.resultRevision);
  if (args.beforeSatisfied === true) {
    if (movement === "advanced") {
      return args.preSatisfiedAdvanced === "indeterminate"
        ? {
            kind: "indeterminate",
            cause:
              `${args.label}: the requested state already held before dispatch ` +
              "and a correct core would have rejected the operation as already satisfied; " +
              "the revision advance cannot be attributed to this dispatch",
          }
        : { kind: "confirmed" };
    }
    if (movement === "unchanged") {
      return {
        kind: "no_op",
        cause:
          `${args.label}: the requested state already held before dispatch ` +
          "and the revision did not advance — legitimate no-op, not a confirmed mutation",
      };
    }
    return {
      kind: "indeterminate",
      cause:
        `${args.label}: the requested state already held before dispatch ` +
        "and the revision movement is unknown — the effect cannot be attributed to this dispatch",
    };
  }
  return {
    kind: "indeterminate",
    cause:
      `${args.label}: the pre-dispatch state could not be determined, ` +
      "so the observed post-state cannot be attributed to this dispatch",
  };
}

/** Map a legacy TASK-442/472 outcome onto the TASK-508 kinds. */
function fromLegacyOutcome(
  outcome: { ok: true } | { ok: false; unavailable: boolean; cause: string },
): DispatchEffectOutcome {
  if (outcome.ok) return { kind: "confirmed" };
  return outcome.unavailable
    ? { kind: "error", unavailable: true, cause: outcome.cause }
    : { kind: "unconfirmed", cause: outcome.cause };
}

/** Verify `CreateEntity`: the new id must be present afterwards
 * (and must not already have been present before dispatch). */
export function verifyCreateEffectOutcome(
  result: DispatchResult,
  entityId: string,
  before?: DispatchBeforeObservation,
): DispatchEffectOutcome {
  const pre = effectPrecheck(result);
  if (!pre.ok) return pre.outcome;
  const legacy = verifyCreateEntityOutcome(result, entityId);
  if (!legacy.ok) return fromLegacyOutcome(legacy);
  const beforeSatisfied =
    before === undefined
      ? null
      : entityRecordInDocument(before.snapshot, entityId) !== undefined;
  if (before !== undefined && beforeSatisfied === true) {
    return {
      kind: "indeterminate",
      cause:
        `create of entity "${entityId}": the id was already present before dispatch; ` +
        "the returned presence cannot be attributed to this create",
    };
  }
  return { kind: "confirmed" };
}

/** Verify `DeleteEntity` (single or batch): every id absent afterwards. */
export function verifyDeleteEffectOutcome(
  result: DispatchResult,
  entityIds: Iterable<string>,
  before?: DispatchBeforeObservation,
): DispatchEffectOutcome {
  const pre = effectPrecheck(result);
  if (!pre.ok) return pre.outcome;
  const requested = [...new Set(entityIds)];
  const legacy = verifyDeleteEntitiesOutcome(result, requested);
  if (!legacy.ok) return fromLegacyOutcome(legacy);
  if (before === undefined) return { kind: "confirmed" };
  const beforeSatisfied = requested.every(
    (id) => entityRecordInDocument(before.snapshot, id) === undefined,
  );
  return classifySatisfied({
    label: `delete of entities (${requested.join(", ")})`,
    beforeSatisfied,
    before,
    resultRevision: result.revision,
    preSatisfiedAdvanced: "indeterminate",
  });
}

/** Verify `AddComponent`: legacy TASK-442 verification, with the
 * TASK-508 no-op/indeterminate split when a `before` is given. */
export function verifyAddEffectOutcome(
  result: DispatchResult,
  entityId: string,
  typeId: string,
  requestedValues: Record<string, unknown> | undefined,
  before?: DispatchBeforeObservation,
): DispatchEffectOutcome {
  const pre = effectPrecheck(result);
  if (!pre.ok) return pre.outcome;
  const legacy = verifyAddComponentOutcome(
    result,
    entityId,
    typeId,
    requestedValues,
  );
  if (!legacy.ok) return fromLegacyOutcome(legacy);
  if (before === undefined) return { kind: "confirmed" };
  const beforeEntity = entityRecordInDocument(before.snapshot, entityId);
  const beforeComponent = componentRecord(beforeEntity, typeId);
  const beforeSatisfied =
    beforeComponent !== undefined &&
    verifyComponentInDocument(before.snapshot, entityId, typeId, {
      requestedValues,
    }).ok;
  return classifySatisfied({
    label: `add of component "${typeId}" on entity "${entityId}"`,
    beforeSatisfied: beforeEntity === undefined ? null : beforeSatisfied,
    before,
    resultRevision: result.revision,
    preSatisfiedAdvanced: "indeterminate",
  });
}

/** Verify `RenameEntity`: the entity carries the new name afterwards. */
export function verifyRenameEffectOutcome(
  result: DispatchResult,
  entityId: string,
  newName: string,
  before?: DispatchBeforeObservation,
): DispatchEffectOutcome {
  const pre = effectPrecheck(result);
  if (!pre.ok) return pre.outcome;
  const label = `rename of entity "${entityId}" to "${newName}"`;
  const after = entityRecordInDocument(pre.snapshot, entityId);
  if (after === undefined) {
    return {
      kind: "unconfirmed",
      cause: `entity "${entityId}" is not present in the returned snapshot; ${label} was not confirmed (sin efecto)`,
    };
  }
  if (after.name !== newName) {
    return {
      kind: "unconfirmed",
      cause: `entity "${entityId}" still carries name ${JSON.stringify(after.name)} in the returned snapshot; ${label} was not confirmed (sin efecto)`,
    };
  }
  const beforeEntity =
    before === undefined
      ? undefined
      : entityRecordInDocument(before.snapshot, entityId);
  return classifySatisfied({
    label,
    beforeSatisfied:
      before === undefined
        ? null
        : beforeEntity === undefined
          ? null
          : beforeEntity.name === newName,
    before,
    resultRevision: result.revision,
  });
}

/** Normalize a parent reference: absent/null/empty all mean root. */
function parentOf(entity: Record<string, unknown>): string | null {
  const parent: unknown = entity.parent;
  return typeof parent === "string" && parent.length > 0 ? parent : null;
}

/** Verify `ReparentEntity`: the entity's parent matches afterwards. */
export function verifyReparentEffectOutcome(
  result: DispatchResult,
  entityId: string,
  newParentId: string | null,
  before?: DispatchBeforeObservation,
): DispatchEffectOutcome {
  const pre = effectPrecheck(result);
  if (!pre.ok) return pre.outcome;
  const label = `reparent of entity "${entityId}" to ${newParentId === null ? "root" : `"${newParentId}"`}`;
  const after = entityRecordInDocument(pre.snapshot, entityId);
  if (after === undefined) {
    return {
      kind: "unconfirmed",
      cause: `entity "${entityId}" is not present in the returned snapshot; ${label} was not confirmed (sin efecto)`,
    };
  }
  if (parentOf(after) !== newParentId) {
    return {
      kind: "unconfirmed",
      cause: `entity "${entityId}" still has parent ${JSON.stringify(parentOf(after))} in the returned snapshot; ${label} was not confirmed (sin efecto)`,
    };
  }
  const beforeEntity =
    before === undefined
      ? undefined
      : entityRecordInDocument(before.snapshot, entityId);
  return classifySatisfied({
    label,
    beforeSatisfied:
      before === undefined
        ? null
        : beforeEntity === undefined
          ? null
          : parentOf(beforeEntity) === newParentId,
    before,
    resultRevision: result.revision,
  });
}

/** Verify `RemoveComponent`: the component type is gone afterwards. */
export function verifyRemoveComponentEffectOutcome(
  result: DispatchResult,
  entityId: string,
  typeId: string,
  before?: DispatchBeforeObservation,
): DispatchEffectOutcome {
  const pre = effectPrecheck(result);
  if (!pre.ok) return pre.outcome;
  const label = `remove of component "${typeId}" from entity "${entityId}"`;
  const after = entityRecordInDocument(pre.snapshot, entityId);
  if (after === undefined) {
    return {
      kind: "unconfirmed",
      cause: `entity "${entityId}" is not present in the returned snapshot; ${label} was not confirmed (sin efecto)`,
    };
  }
  if (componentRecord(after, typeId) !== undefined) {
    return {
      kind: "unconfirmed",
      cause: `component "${typeId}" is still present on entity "${entityId}" in the returned snapshot; ${label} was not confirmed (sin efecto)`,
    };
  }
  const beforeEntity =
    before === undefined
      ? undefined
      : entityRecordInDocument(before.snapshot, entityId);
  return classifySatisfied({
    label,
    beforeSatisfied:
      before === undefined
        ? null
        : beforeEntity === undefined
          ? null
          : componentRecord(beforeEntity, typeId) === undefined,
    before,
    resultRevision: result.revision,
  });
}

/** Does the entity carry `value` at `fieldPath` of `typeId`? */
function fieldEffectSatisfied(
  snapshot: unknown,
  entityId: string,
  typeId: string,
  fieldPath: string,
  value: unknown,
): boolean | null {
  const entity = entityRecordInDocument(snapshot, entityId);
  if (entity === undefined) return null;
  const component = componentRecord(entity, typeId);
  if (component === undefined) return false;
  const resolved = resolveFieldPath(component.values, fieldPath);
  return resolved.found && jsonValueEqual(value, resolved.value);
}

/** Verify `SetComponentField`: the dotted field carries the value afterwards. */
export function verifySetComponentFieldEffectOutcome(
  result: DispatchResult,
  entityId: string,
  typeId: string,
  fieldPath: string,
  value: unknown,
  before?: DispatchBeforeObservation,
): DispatchEffectOutcome {
  const pre = effectPrecheck(result);
  if (!pre.ok) return pre.outcome;
  const label = `set of field "${fieldPath}" on component "${typeId}" of entity "${entityId}"`;
  const afterSatisfied = fieldEffectSatisfied(
    pre.snapshot,
    entityId,
    typeId,
    fieldPath,
    value,
  );
  if (afterSatisfied !== true) {
    return {
      kind: "unconfirmed",
      cause:
        afterSatisfied === null
          ? `entity "${entityId}" is not present in the returned snapshot; ${label} was not confirmed (sin efecto)`
          : `field "${fieldPath}" of component "${typeId}" on entity "${entityId}" does not carry the requested value in the returned snapshot; ${label} was not confirmed (sin efecto)`,
    };
  }
  return classifySatisfied({
    label,
    beforeSatisfied:
      before === undefined
        ? null
        : fieldEffectSatisfied(
            before.snapshot,
            entityId,
            typeId,
            fieldPath,
            value,
          ),
    before,
    resultRevision: result.revision,
  });
}

/** Verify `SetComponentFieldOnMultiple`: every entity carries the value. */
export function verifySetComponentFieldMultipleEffectOutcome(
  result: DispatchResult,
  entityIds: Iterable<string>,
  typeId: string,
  fieldPath: string,
  value: unknown,
  before?: DispatchBeforeObservation,
): DispatchEffectOutcome {
  const pre = effectPrecheck(result);
  if (!pre.ok) return pre.outcome;
  const requested = [...new Set(entityIds)];
  const label = `set of field "${fieldPath}" on component "${typeId}" of entities (${requested.join(", ")})`;
  const failing = requested.filter(
    (id) =>
      fieldEffectSatisfied(pre.snapshot, id, typeId, fieldPath, value) !== true,
  );
  if (failing.length > 0) {
    return {
      kind: "unconfirmed",
      cause: `entities ${failing.map((id) => `"${id}"`).join(", ")} do not carry the requested field value in the returned snapshot; ${label} was not confirmed (sin efecto)`,
    };
  }
  const beforeSatisfied =
    before === undefined
      ? null
      : requested.every(
          (id) =>
            fieldEffectSatisfied(
              before.snapshot,
              id,
              typeId,
              fieldPath,
              value,
            ) === true,
        );
  return classifySatisfied({
    label,
    beforeSatisfied:
      before === undefined
        ? null
        : requested.some(
              (id) =>
                fieldEffectSatisfied(
                  before.snapshot,
                  id,
                  typeId,
                  fieldPath,
                  value,
                ) === null,
            )
          ? null
          : beforeSatisfied,
    before,
    resultRevision: result.revision,
  });
}

// ── TASK-729: shared entity-mutation application (GUI + WebMCP) ──────

/**
 * Blocked-edit cause for a known pending detached custody
 * (TASK-505 wording, shared by the controller dispatch core and
 * the gateway-lane application below): the command did not run,
 * so retrying it after a restore is no repeat.
 */
function custodyPendingCause(
  pending: Extract<CustodyStatus, { status: "pending" }>,
): string {
  return (
    `edit blocked: detached custody pending for origin '${pending.originPath ?? "<unknown>"}' ` +
    "— restore pending custody first; command did not run"
  );
}

/**
 * One entity-mutation intention, surface-independent (TASK-729):
 * the GUI handlers and the WebMCP executors both express WHAT
 * must change here and nothing else — the wire command is built
 * once by `buildEntityMutationCommand`, the envelope once by
 * `buildEntityMutationEnvelope`, and the returned snapshot is
 * confirmed once by `verifyEntityMutationEffect`. Surface policy
 * that predates the sharing stays at the edges, as parameters:
 * the GUI create template (visible starter components vs the
 * agent's caller-supplied list), GUI multi-edit destination
 * resolution, and authorship (`user`/`keyboard` vs
 * `agent:webmcp`). `DeleteEntity` vs `Batch` keeps its distinct
 * wire: one id dispatches a single delete, many dispatch one
 * atomic batch — both surfaces already spoke exactly that.
 */
export type EntityMutationIntent =
  | { kind: "create"; entityId: string; name: string; components: unknown }
  | { kind: "rename"; entityId: string; newName: string }
  | { kind: "delete"; entityIds: string[] }
  | {
      kind: "reparent";
      entityId: string;
      newParentId: string | null;
      /**
       * Pre-state parent for inverse generation. `undefined`
       * omits the informational wire key (the WebMCP lane today);
       * `null` sends it explicitly (the GUI lane today). The Rust
       * processor populates it during apply when absent.
       */
      oldParentId?: string | null;
    }
  | {
      kind: "addComponent";
      entityId: string;
      typeId: string;
      values: Record<string, unknown>;
    }
  | { kind: "removeComponent"; entityId: string; typeId: string }
  | {
      kind: "setField";
      entityId: string;
      typeId: string;
      fieldPath: string;
      value: unknown;
    }
  | {
      kind: "setFieldMultiple";
      entityIds: string[];
      typeId: string;
      fieldPath: string;
      value: unknown;
    };

/**
 * Envelope authorship for one application (TASK-729): the one
 * axis on which the surfaces legitimately differ. The timestamp
 * is the caller's clock reading (tests pin it on the WebMCP
 * lane); `rationale` rides only when the caller supplies it
 * (the GUI multi-edit lane today).
 */
export interface EntityMutationAuthorship {
  authorship: string;
  timestamp: number;
  rationale?: string;
}

/** Build the wire command for an intention (single source). */
export function buildEntityMutationCommand(
  intent: EntityMutationIntent,
): Record<string, unknown> {
  switch (intent.kind) {
    case "create":
      return {
        type: "CreateEntity",
        id: intent.entityId,
        name: intent.name,
        components: intent.components,
      };
    case "rename":
      return {
        type: "RenameEntity",
        entity_id: intent.entityId,
        new_name: intent.newName,
      };
    case "delete":
      if (intent.entityIds.length === 1) {
        return { type: "DeleteEntity", id: intent.entityIds[0] };
      }
      return {
        type: "Batch",
        label: `Delete ${intent.entityIds.length} entities`,
        commands: intent.entityIds.map((id) => ({ type: "DeleteEntity", id })),
      };
    case "reparent": {
      const command: Record<string, unknown> = {
        type: "ReparentEntity",
        entity_id: intent.entityId,
      };
      if (intent.oldParentId !== undefined) {
        command.old_parent = intent.oldParentId;
      }
      // Root is the ABSENT key on the wire (Rust `Option` with
      // serde default — the WebMCP lane's proven shape); the GUI
      // lane's explicit null means the same `None` there.
      if (intent.newParentId !== null) {
        command.new_parent = intent.newParentId;
      }
      return command;
    }
    case "addComponent":
      return {
        type: "AddComponent",
        entity_id: intent.entityId,
        type_id: intent.typeId,
        values: intent.values,
      };
    case "removeComponent":
      return {
        type: "RemoveComponent",
        entity_id: intent.entityId,
        type_id: intent.typeId,
      };
    case "setField":
      return {
        type: "SetComponentField",
        entity_id: intent.entityId,
        type_id: intent.typeId,
        field_path: intent.fieldPath,
        value: intent.value,
      };
    case "setFieldMultiple":
      return {
        type: "SetComponentFieldOnMultiple",
        entity_ids: intent.entityIds,
        type_id: intent.typeId,
        field_path: intent.fieldPath,
        value: intent.value,
      };
  }
}

/** Build the dispatch envelope: shared command + caller authorship. */
export function buildEntityMutationEnvelope(
  intent: EntityMutationIntent,
  authorship: EntityMutationAuthorship,
): { command: Record<string, unknown>; metadata: Record<string, unknown> } {
  return {
    command: buildEntityMutationCommand(intent),
    metadata: {
      authorship: authorship.authorship,
      timestamp: authorship.timestamp,
      ...(authorship.rationale !== undefined
        ? { rationale: authorship.rationale }
        : {}),
    },
  };
}

/** Confirm an intention's EFFECT in a dispatch result (single source). */
export function verifyEntityMutationEffect(
  intent: EntityMutationIntent,
  result: DispatchResult,
  before?: DispatchBeforeObservation,
): DispatchEffectOutcome {
  switch (intent.kind) {
    case "create":
      return verifyCreateEffectOutcome(result, intent.entityId, before);
    case "rename":
      return verifyRenameEffectOutcome(
        result,
        intent.entityId,
        intent.newName,
        before,
      );
    case "delete":
      return verifyDeleteEffectOutcome(result, intent.entityIds, before);
    case "reparent":
      return verifyReparentEffectOutcome(
        result,
        intent.entityId,
        intent.newParentId,
        before,
      );
    case "addComponent":
      return verifyAddEffectOutcome(
        result,
        intent.entityId,
        intent.typeId,
        intent.values,
        before,
      );
    case "removeComponent":
      return verifyRemoveComponentEffectOutcome(
        result,
        intent.entityId,
        intent.typeId,
        before,
      );
    case "setField":
      return verifySetComponentFieldEffectOutcome(
        result,
        intent.entityId,
        intent.typeId,
        intent.fieldPath,
        intent.value,
        before,
      );
    case "setFieldMultiple":
      return verifySetComponentFieldMultipleEffectOutcome(
        result,
        intent.entityIds,
        intent.typeId,
        intent.fieldPath,
        intent.value,
        before,
      );
  }
}

/**
 * Minimal gateway seam `applyEntityMutation` needs (TASK-729).
 * The real `EditorGateway` satisfies it; the WebMCP adapter's
 * structural gateway-like satisfies it once it forwards the
 * optional custody probe; tests stub exactly these three calls.
 */
export interface EntityMutationGatewayLike {
  observeSceneSnapshot(maxAttempts?: number): Promise<SceneObservation>;
  dispatchCommand(envelope: unknown): Promise<GatewayDispatchResult>;
  /**
   * Optional TASK-505 probe. When present and known-pending, the
   * application blocks BEFORE dispatching (the command did not
   * run); an unreadable probe keeps the legacy unguarded lane,
   * mirroring the controller. The controller lane omits it here
   * because its dispatch core probes custody itself.
   */
  getPendingCustodyStatus?: EditorGateway["getPendingCustodyStatus"];
}

/**
 * Outcome of ONE shared entity-mutation application (TASK-729):
 * - `observation_failed`: no coherent pre-dispatch pair could be
 *   observed (unstable/contended/error, or no document open) —
 *   NOTHING was dispatched; the raw observation rides along so
 *   each surface maps it in its own presentation vocabulary.
 * - `custody_pending`: known pending detached custody blocked the
 *   edit before dispatch — the command did not run.
 * - `completed`: exactly one dispatch ran; `outcome` is the
 *   verified effect verdict over its own returned snapshot.
 *   Only `confirmed` may be presented as a successful mutation.
 */
export type EntityMutationApplication =
  | { status: "observation_failed"; observation: SceneObservation }
  | {
      status: "custody_pending";
      cause: string;
      code: typeof CUSTODY_PENDING_CODE;
    }
  | {
      status: "completed";
      before: DispatchBeforeObservation;
      result: DispatchResult;
      outcome: DispatchEffectOutcome;
    };

/**
 * Apply one entity-mutation intention through a gateway-like
 * lane: custody probe (when offered) → ONE coherent
 * pre-dispatch observation → shared envelope → exactly ONE
 * dispatch → shared effect verification against the returned
 * snapshot. This is the single application path the GUI
 * (through `SceneStateController.dispatchEntityMutation`, whose
 * dispatch step publishes) and WebMCP (directly over the
 * gateway) both consume — construction and confirmation rules
 * exist only here and in the `verify*EffectOutcome` ports.
 */
export async function applyEntityMutation(
  gateway: EntityMutationGatewayLike,
  intent: EntityMutationIntent,
  authorship: EntityMutationAuthorship,
): Promise<EntityMutationApplication> {
  if (gateway.getPendingCustodyStatus) {
    try {
      const custody = await gateway.getPendingCustodyStatus();
      if (custody.ok && custody.value.status === "pending") {
        return {
          status: "custody_pending",
          code: CUSTODY_PENDING_CODE,
          cause: custodyPendingCause(custody.value),
        };
      }
    } catch {
      // A throwing probe keeps the last-known lane (unguarded),
      // exactly as the controller's `syncCustodyStatus` behaves.
    }
  }
  let observation: SceneObservation;
  try {
    observation = await gateway.observeSceneSnapshot(OBSERVE_ATTEMPTS);
  } catch (e) {
    return {
      status: "observation_failed",
      observation: {
        status: "error",
        error: e instanceof Error ? e.message : String(e),
      },
    };
  }
  if (
    observation.status !== "ok" ||
    observation.snapshot === null ||
    observation.snapshot === undefined
  ) {
    return { status: "observation_failed", observation };
  }
  const before: DispatchBeforeObservation = {
    snapshot: observation.snapshot,
    revision: observation.revision,
  };
  const envelope = buildEntityMutationEnvelope(intent, authorship);
  const raw = await gateway.dispatchCommand(envelope);
  // Single seam between the gateway spelling (`snapshot: unknown`)
  // and the controller spelling (`snapshot: SceneDocument`): the
  // result FORM is validated by the verifier precheck (and, on
  // the real gateway, at its frontier) before anything reads it.
  const result = raw as unknown as DispatchResult;
  const outcome = verifyEntityMutationEffect(intent, result, before);
  return { status: "completed", before, result, outcome };
}

// ── TASK-496: selection intent across an async mutation flight ────────

/**
 * Snapshot of the user's selection intent at one instant: the
 * active document (registered scene id, `null` when none) plus the
 * selected entity ids. Handlers capture one before `await`ing a
 * dispatch and compare it with the intent current at completion: a
 * verified completion must never overwrite a newer intent.
 *
 * TASK-512 extends the TASK-496 value snapshot with two EVENT
 * generations the production handler always supplies:
 * - `documentGeneration` bumps on every real document-instance
 *   change — scene switch (including A→B→A returns to the same id)
 *   and explicit reloads — so a stale completion cannot write into
 *   a newer document that happens to reuse the id string.
 * - `selectionGeneration` bumps on every selection-set change.
 *   Policy (AC2): intent is event-based — select B then back to A
 *   during a flight MOVED (the last deliberate selection wins a
 *   create's focus grab). Focus-only gestures with no
 *   selection-set change do not bump and do not move the intent.
 * Snapshots captured without generations (legacy/test callers)
 * keep the TASK-496 pure value comparison.
 */
export interface SelectionIntentSnapshot {
  documentId: string | null;
  documentGeneration: number;
  selectedIds: string[];
  selectionGeneration: number;
}

/** Copy the current selection intent (ids deduplicated, copied). */
export function captureSelectionIntent(
  documentId: string | null,
  selectedIds: Iterable<string>,
  generations?: {
    documentGeneration?: number;
    selectionGeneration?: number;
  },
): SelectionIntentSnapshot {
  return {
    documentId,
    documentGeneration: generations?.documentGeneration ?? 0,
    selectedIds: [...new Set(selectedIds)],
    selectionGeneration: generations?.selectionGeneration ?? 0,
  };
}

/**
 * True when the intent moved between the two snapshots: another
 * document or document instance, any selection event, or a
 * different selected-id set (order-insensitive). With no
 * generations recorded, selecting away and back to the same set
 * nets to unchanged (the TASK-496 value fallback); with
 * generations, the away-and-back events themselves count.
 */
export function selectionIntentChanged(
  before: SelectionIntentSnapshot,
  after: SelectionIntentSnapshot,
): boolean {
  if (before.documentId !== after.documentId) return true;
  if (before.documentGeneration !== after.documentGeneration) return true;
  if (before.selectionGeneration !== after.selectionGeneration) return true;
  if (before.selectedIds.length !== after.selectedIds.length) return true;
  const afterIds = new Set(after.selectedIds);
  return before.selectedIds.some((id) => !afterIds.has(id));
}

/**
 * Selection-set movement only (TASK-512): true when the user
 * changed the selection between the snapshots, ignoring document
 * identity/instance. Used by completions that change the document
 * themselves (Load/Open sample): their own document bump must not
 * mask — or fake — a user selection made during the flight.
 */
export function selectionSetMoved(
  before: SelectionIntentSnapshot,
  after: SelectionIntentSnapshot,
): boolean {
  if (before.selectionGeneration !== after.selectionGeneration) return true;
  if (before.selectedIds.length !== after.selectedIds.length) return true;
  const afterIds = new Set(after.selectedIds);
  return before.selectedIds.some((id) => !afterIds.has(id));
}

/**
 * Create completion (TASK-496): the new entity takes selection +
 * focus only when the intent at completion is still the intent
 * from dispatch time. Any selection change or document switch
 * during the flight wins; the created entity still lands in the
 * document either way.
 */
export function createdEntityTakesSelection(
  before: SelectionIntentSnapshot,
  after: SelectionIntentSnapshot,
): boolean {
  return !selectionIntentChanged(before, after);
}

/**
 * Delete completion (TASK-496): semantic removal against the
 * selection current at completion — only verified-deleted ids are
 * removed, everything else (including ids selected during the
 * flight) survives. Returns the next selected ids, or `null` when
 * the completion must not write the selection at all: the document
 * changed during the flight (the new document's selection is not
 * this mutation's to touch), or nothing selected was deleted (the
 * current set already is the result).
 */
export function selectionAfterVerifiedDelete(
  before: SelectionIntentSnapshot,
  after: SelectionIntentSnapshot,
  deletedIds: Iterable<string>,
): string[] | null {
  if (before.documentId !== after.documentId) return null;
  if (before.documentGeneration !== after.documentGeneration) return null;
  const deleted = new Set(deletedIds);
  const afterIds = new Set(after.selectedIds);
  const next = [...afterIds].filter((id) => !deleted.has(id));
  return next.length === afterIds.size ? null : next;
}

/**
 * Undo/Redo completion (TASK-512, extends TASK-496): semantic
 * reconciliation against the selection CURRENT at completion —
 * only ids the history operation provably removed (absent from
 * the post-operation alive set) leave it; a selection made during
 * the flight survives untouched, and a restored entity is never
 * auto-selected. Returns the next selected ids, or `null` when
 * the completion must not write the selection at all: the
 * document changed or was re-instantiated during the flight, or
 * the alive set is unverified (`null`, unparseable snapshot).
 * The document itself is already restored by the bridge either
 * way; only the selection write is gated.
 */
export function selectionAfterHistory(
  before: SelectionIntentSnapshot,
  after: SelectionIntentSnapshot,
  aliveIds: Iterable<string> | null,
): string[] | null {
  if (before.documentId !== after.documentId) return null;
  if (before.documentGeneration !== after.documentGeneration) return null;
  if (aliveIds === null) return null;
  const alive = new Set(aliveIds);
  const afterIds = new Set(after.selectedIds);
  const next = [...afterIds].filter((id) => alive.has(id));
  return next.length === afterIds.size ? null : next;
}
