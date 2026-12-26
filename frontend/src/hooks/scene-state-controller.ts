import type {
  CustodyStatus,
  EditorGateway,
  RestoreCustodyResult,
  SceneObservation,
} from "../services/EditorGateway";
import {
  CUSTODY_PENDING_CODE,
  isExportUnavailableError,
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

  private async dispatchNow(envelope: object): Promise<DispatchResult> {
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
        const pending = this.custody;
        return {
          error:
            `edit blocked: detached custody pending for origin '${pending.originPath ?? "<unknown>"}' ` +
            "— restore pending custody first; command did not run",
          code: CUSTODY_PENDING_CODE,
        };
      }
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

// ── TASK-496: selection intent across an async mutation flight ────────

/**
 * Snapshot of the user's selection intent at one instant: the
 * active document (registered scene id, `null` when none) plus the
 * selected entity ids. Handlers capture one before `await`ing a
 * dispatch and compare it with the intent current at completion: a
 * verified completion must never overwrite a newer intent.
 */
export interface SelectionIntentSnapshot {
  documentId: string | null;
  selectedIds: string[];
}

/** Copy the current selection intent (ids deduplicated, copied). */
export function captureSelectionIntent(
  documentId: string | null,
  selectedIds: Iterable<string>,
): SelectionIntentSnapshot {
  return { documentId, selectedIds: [...new Set(selectedIds)] };
}

/**
 * True when the intent moved between the two snapshots: another
 * document, or a different selected-id set (order-insensitive).
 * Selecting away and back to the same set nets to unchanged — the
 * completion then behaves as if nobody interfered, which is
 * exactly the user's final intent.
 */
export function selectionIntentChanged(
  before: SelectionIntentSnapshot,
  after: SelectionIntentSnapshot,
): boolean {
  if (before.documentId !== after.documentId) return true;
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
  const deleted = new Set(deletedIds);
  const afterIds = new Set(after.selectedIds);
  const next = [...afterIds].filter((id) => !deleted.has(id));
  return next.length === afterIds.size ? null : next;
}
