import type {
  AssetLogState,
  SceneAssetCatalogEntry,
  SceneInstance,
} from "../services/scene-assets";
import type {
  ReadResult,
  SceneAssetCatalogSnapshot,
} from "../services/EditorGateway";

/**
 * Per-resource refresh state for `useSceneAssets` (TASK-473, R9-E).
 *
 * Formerly the three refresh reads (catalog, log state, instances)
 * shared one `error` cell: every success wrote `null`, so a correct
 * history/log read finishing after a failed catalog read erased the
 * catalog diagnostic — the visible result depended on completion
 * order. Here each read owns its slot: a success clears only its own
 * slot, a failure sets only its own slot and keeps the last good
 * value, and the resource identity comes from which read settled
 * (structural), never from parsing the error text.
 *
 * Staleness: overlapping refreshes of the same resource are
 * sequenced; only the newest invocation may publish, so a slow older
 * response cannot overwrite a newer one. Identical payloads keep the
 * previous references and identical outcomes publish nothing, so an
 * unchanged refresh forces no extra render in the React wiring.
 *
 * The catalog is consumed in the gateway's normalized shape
 * (`ReadResult<SceneAssetCatalogSnapshot>`): entries are used as-is
 * and an `{ ok: false }` error is surfaced verbatim — the previous
 * second reinterpretation of the raw bridge array/object in the hook
 * is gone.
 *
 * Document identity (TASK-494, R11-E): every log-state observation
 * is published tagged with the asset it was read under
 * (`logStateAssetId`), and a monotonic document epoch
 * (`beginDocument`/`endDocument`/`abortDocument`) invalidates the
 * previous document's in-flight reads. A log read that settles
 * after the document changed or closed — or after `resetLogState()`
 * — never publishes its value or its diagnostic. With no active
 * asset the log state is *absent* (`logStateAssetId === null`, no
 * fetch at all); a known empty log is the default value tagged
 * with the active asset; a failure keeps that tag and sets only
 * the `logState` slot. The catalog is document-independent: epoch
 * transitions never touch its entries or diagnostic, and the
 * instances resource (scene-scoped) keeps its own slot and seq.
 *
 * Slot-mutation order (TASK-517, R12-N): the epoch above guards
 * what the frontend *publishes*, but the backend owns a single
 * document slot — concurrent `openSceneAsset`/`closeSceneAsset`
 * calls could complete at the bridge out of intent order and
 * leave that slot holding the wrong asset (or nothing) while the
 * snapshot names another. `runSlotMutation` therefore serializes
 * every slot mutation in intent order through one tail chain:
 * each operation reaches the backend only after the previous
 * intent's mutation settled, so completion order can no longer
 * invert issue order, a late close enqueued before an open still
 * executes *before* it, and a tail failure never poisons the next
 * intent. Opens and saves pass `skipIfSuperseded`: an intent
 * whose epoch was superseded before its turn never touches the
 * backend at all. Closes and dispatches always execute when
 * their turn comes — in order, never on a newer asset.
 *
 * Absence of a loaded scene is a typed cause
 * (`NoSceneLoadedError`, `code === "NO_SCENE_LOADED"`), produced
 * once at the hook's adapter boundary from the bridge's exact
 * absence string. The controller branches on the type/code, never
 * on message text.
 */

export type SceneAssetRefreshResource = "catalog" | "logState" | "instances";

/** Every surface that can carry its own diagnostic, incl. `open()`. */
export type SceneAssetResource = SceneAssetRefreshResource | "document";

export type SceneAssetResourceErrors = Record<
  SceneAssetResource,
  string | null
>;

/** Human-readable resource names for panel diagnostics (TASK-473 AC2). */
export const SCENE_ASSET_RESOURCE_LABELS: Record<SceneAssetResource, string> = {
  catalog: "Scene asset catalog",
  logState: "Scene asset log state",
  instances: "Scene instances",
  document: "Scene asset document",
};

export interface SceneAssetsSnapshot {
  entries: SceneAssetCatalogEntry[];
  logState: AssetLogState;
  instances: Record<string, SceneInstance>;
  errors: SceneAssetResourceErrors;
  /** Asset begun via `beginDocument()`; null when none is active. */
  activeAssetId: string | null;
  /**
   * Identity the published `logState` observation belongs to:
   * the active asset for a known (possibly empty) log, or null
   * when no log observation exists (absence, TASK-494).
   */
  logStateAssetId: string | null;
  /** Monotonic document generation; bumps on begin/end/abort. */
  documentEpoch: number;
}

export interface SceneAssetsControllerDeps {
  /** Gateway read, already normalized to `{ entries, warnings }`. */
  fetchCatalog: () => Promise<ReadResult<SceneAssetCatalogSnapshot>>;
  fetchLogState: () => Promise<AssetLogState>;
  fetchInstances: () => Promise<Record<string, SceneInstance>>;
}

export const DEFAULT_ASSET_LOG_STATE: AssetLogState = {
  size: 0,
  can_undo: false,
  can_redo: false,
  cursor: 0,
  dirty: false,
};

const EMPTY_ERRORS: SceneAssetResourceErrors = {
  catalog: null,
  logState: null,
  instances: null,
  document: null,
};

/**
 * Typed benign absence (TASK-494): the instances read runs before
 * any scene is loaded on a fresh page and the bridge rejects with
 * exactly `NO_SCENE_LOADED_MESSAGE`. It is neutral — it neither
 * publishes instances nor touches the instances diagnostic.
 * Producers classify that one exact bridge string into
 * `NoSceneLoadedError` at their boundary (the hook's adapter);
 * consumers branch on the type/code below, never on message text
 * (a substring is not a cause: a real failure whose message merely
 * mentions a scene still surfaces).
 */
export const NO_SCENE_LOADED_CODE = "NO_SCENE_LOADED";

export const NO_SCENE_LOADED_MESSAGE =
  "No scene loaded \u2014 call load_scene_json first";

export class NoSceneLoadedError extends Error {
  readonly code = NO_SCENE_LOADED_CODE;

  constructor(message: string = NO_SCENE_LOADED_MESSAGE) {
    super(message);
    this.name = "NoSceneLoadedError";
  }
}

/** Structural typed-cause check: instanceof or the stable `code`. */
export function isNoSceneLoadedCause(e: unknown): boolean {
  if (e instanceof NoSceneLoadedError) return true;
  if (typeof e !== "object" || e === null) return false;
  return (e as { code?: unknown }).code === NO_SCENE_LOADED_CODE;
}

/** Outcome of a serialized backend-slot mutation (TASK-517). */
export type SlotMutationOutcome<T> =
  { status: "applied"; value: T } | { status: "superseded" };

export interface SlotMutationOptions {
  /**
   * When true, an operation whose epoch was superseded before its
   * turn resolves `{ status: "superseded" }` without ever calling
   * the backend (opens, saves). Defaults to false: the operation
   * always executes in intent order when its turn comes (closes,
   * dispatches and undo/redo).
   */
  skipIfSuperseded?: boolean;
}

/** Same message-or-fallback rule the hook applied to thrown values. */
function errorMessage(e: unknown, fallback: string): string {
  return e instanceof Error ? e.message : String(e) || fallback;
}

function withError(
  errors: SceneAssetResourceErrors,
  resource: SceneAssetResource,
  message: string | null,
): SceneAssetResourceErrors {
  return errors[resource] === message
    ? errors
    : { ...errors, [resource]: message };
}

export class SceneAssetsController {
  private snapshot: SceneAssetsSnapshot = {
    entries: [],
    logState: DEFAULT_ASSET_LOG_STATE,
    instances: {},
    errors: EMPTY_ERRORS,
    activeAssetId: null,
    logStateAssetId: null,
    documentEpoch: 0,
  };
  /** Source of truth for the epoch; mirrored into each snapshot. */
  private documentEpoch = 0;
  private readonly seq: Record<SceneAssetRefreshResource, number> = {
    catalog: 0,
    logState: 0,
    instances: 0,
  };
  private readonly listeners = new Set<() => void>();
  /** Tail of the slot-mutation chain (TASK-517); never rejects. */
  private slotTail: Promise<void> = Promise.resolve();

  constructor(private readonly deps: SceneAssetsControllerDeps) {}

  getSnapshot = (): SceneAssetsSnapshot => this.snapshot;

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  /** Drop every in-flight response (unmount): nothing publishes after. */
  invalidate(): void {
    this.seq.catalog += 1;
    this.seq.logState += 1;
    this.seq.instances += 1;
    this.documentEpoch += 1;
  }

  private publish(next: SceneAssetsSnapshot): void {
    if (next === this.snapshot) return;
    this.snapshot =
      next.documentEpoch === this.documentEpoch
        ? next
        : { ...next, documentEpoch: this.documentEpoch };
    for (const listener of [...this.listeners]) listener();
  }

  /** Current document generation token (TASK-494). */
  getDocumentEpoch(): number {
    return this.documentEpoch;
  }

  /** True while no begin/end/abort/invalidate superseded `epoch`. */
  isCurrentDocumentEpoch(epoch: number): boolean {
    return epoch === this.documentEpoch;
  }

  /**
   * True iff `assetId` is the active document *under the epoch
   * captured when the caller issued its operation* (TASK-517):
   * the live-identity check a late confirmation (delete, save)
   * must pass before it may act on the current session. An ABA
   * reopen of the same id under a newer epoch does not satisfy
   * an older token.
   */
  isCurrentActiveAsset(assetId: string, epoch: number): boolean {
    return (
      epoch === this.documentEpoch && this.snapshot.activeAssetId === assetId
    );
  }

  /**
   * Run one backend-slot mutation serialized after every previous
   * intent's mutation (TASK-517). The operation is invoked only
   * when its turn comes, so backend completion order can never
   * invert intent order. With `skipIfSuperseded`, an epoch already
   * superseded at invocation time resolves as superseded without
   * calling the backend. A rejected operation rejects only its
   * own result; the tail itself always settles resolved, so the
   * next intent still runs.
   */
  runSlotMutation<T>(
    epoch: number,
    operation: () => Promise<T>,
    options: SlotMutationOptions = {},
  ): Promise<SlotMutationOutcome<T>> {
    const task = async (): Promise<SlotMutationOutcome<T>> => {
      if (options.skipIfSuperseded && epoch !== this.documentEpoch) {
        return { status: "superseded" };
      }
      const value = await operation();
      return { status: "applied", value };
    };
    const result = this.slotTail.then(task);
    this.slotTail = result.then(
      () => undefined,
      () => undefined,
    );
    return result;
  }

  /**
   * Begin opening `assetId`: bump the epoch (every earlier read is
   * now stale), tag a known-empty log with the incoming asset and
   * clear the previous document's log/document diagnostics. The
   * catalog and instances observations are independent and kept.
   * Returns the epoch token the caller must re-check before
   * publishing anything derived from its async steps.
   */
  beginDocument(assetId: string): number {
    this.documentEpoch += 1;
    this.seq.logState += 1;
    const prev = this.snapshot;
    const errors = withError(
      withError(prev.errors, "logState", null),
      "document",
      null,
    );
    this.publish({
      ...prev,
      activeAssetId: assetId,
      logState: DEFAULT_ASSET_LOG_STATE,
      logStateAssetId: assetId,
      errors,
    });
    return this.documentEpoch;
  }

  /**
   * Close the active document: bump the epoch, drop the log
   * observation to absence and clear its diagnostics. Catalog and
   * instances (scene-scoped) are untouched.
   */
  endDocument(): void {
    this.documentEpoch += 1;
    this.seq.logState += 1;
    const prev = this.snapshot;
    const errors = withError(
      withError(prev.errors, "logState", null),
      "document",
      null,
    );
    this.publish({
      ...prev,
      activeAssetId: null,
      logState: DEFAULT_ASSET_LOG_STATE,
      logStateAssetId: null,
      errors,
    });
  }

  /**
   * Abort a begun document that failed to open, if its epoch is
   * still current (a superseded open owns nothing). Clears the
   * identity/log like `endDocument()` but keeps the `document`
   * diagnostic slot for the caller to record the failure into.
   */
  abortDocument(epoch: number): boolean {
    if (epoch !== this.documentEpoch) return false;
    this.documentEpoch += 1;
    this.seq.logState += 1;
    const prev = this.snapshot;
    this.publish({
      ...prev,
      activeAssetId: null,
      logState: DEFAULT_ASSET_LOG_STATE,
      logStateAssetId: null,
      errors: withError(prev.errors, "logState", null),
    });
    return true;
  }

  /** Set/clear one slot; publishes only when that slot actually changes. */
  recordError(resource: SceneAssetResource, message: string | null): void {
    const errors = withError(this.snapshot.errors, resource, message);
    if (errors === this.snapshot.errors) return;
    this.publish({ ...this.snapshot, errors });
  }

  /**
   * Restore the default log state, if changed — and invalidate
   * any in-flight log read first (TASK-494): a delayed response
   * must never resurrect the pre-reset value. Identity tags and
   * diagnostics are kept; use `endDocument()` for a close.
   */
  resetLogState(): void {
    this.seq.logState += 1;
    if (this.snapshot.logState === DEFAULT_ASSET_LOG_STATE) return;
    this.publish({ ...this.snapshot, logState: DEFAULT_ASSET_LOG_STATE });
  }

  async refreshCatalog(): Promise<void> {
    const seq = ++this.seq.catalog;
    try {
      const result = await this.deps.fetchCatalog();
      if (seq !== this.seq.catalog) return; // stale: a newer read owns the slot
      if (!result.ok) {
        this.recordError(
          "catalog",
          result.error || "useSceneAssets: refreshCatalog failed",
        );
        return;
      }
      // Normalized gateway shape: consume entries verbatim, no
      // second array/object reinterpretation (TASK-473).
      const incoming = result.value.entries as SceneAssetCatalogEntry[];
      const prev = this.snapshot;
      const entries =
        JSON.stringify(prev.entries) === JSON.stringify(incoming)
          ? prev.entries
          : [...incoming];
      const errors = withError(prev.errors, "catalog", null);
      if (entries === prev.entries && errors === prev.errors) return;
      this.publish({ ...prev, entries, errors });
    } catch (e) {
      if (seq !== this.seq.catalog) return;
      this.recordError(
        "catalog",
        errorMessage(e, "useSceneAssets: refreshCatalog failed"),
      );
    }
  }

  async refreshLogState(): Promise<void> {
    const assetId = this.snapshot.activeAssetId;
    // Absence (TASK-494): no active asset, no observation — do not
    // even query the bridge for another document's log.
    if (assetId === null) return;
    const epoch = this.documentEpoch;
    const seq = ++this.seq.logState;
    const stale = (): boolean =>
      seq !== this.seq.logState ||
      epoch !== this.documentEpoch ||
      this.snapshot.activeAssetId !== assetId;
    try {
      const state = await this.deps.fetchLogState();
      if (stale()) return; // doc changed/closed/reset while reading
      const prev = this.snapshot;
      const p = prev.logState;
      const logState =
        p.size === state.size &&
        p.can_undo === state.can_undo &&
        p.can_redo === state.can_redo &&
        p.cursor === state.cursor &&
        p.dirty === state.dirty
          ? p
          : state;
      const errors = withError(prev.errors, "logState", null);
      if (logState === p && errors === prev.errors) return;
      this.publish({ ...prev, logState, logStateAssetId: assetId, errors });
    } catch (e) {
      if (stale()) return;
      this.recordError(
        "logState",
        errorMessage(e, "useSceneAssets: refreshLogState failed"),
      );
    }
  }

  async refreshInstances(): Promise<void> {
    const seq = ++this.seq.instances;
    try {
      const inst = await this.deps.fetchInstances();
      if (seq !== this.seq.instances) return;
      const prev = this.snapshot;
      const instances =
        JSON.stringify(prev.instances) === JSON.stringify(inst)
          ? prev.instances
          : inst;
      const errors = withError(prev.errors, "instances", null);
      if (instances === prev.instances && errors === prev.errors) return;
      this.publish({ ...prev, instances, errors });
    } catch (e) {
      if (seq !== this.seq.instances) return;
      const message = errorMessage(
        e,
        "useSceneAssets: refreshInstances failed",
      );
      if (isNoSceneLoadedCause(e)) return; // typed benign absence
      this.recordError("instances", message);
    }
  }

  /** Full refresh: every read settles into its own slot independently. */
  async refresh(): Promise<void> {
    await Promise.all([
      this.refreshCatalog(),
      this.refreshLogState(),
      this.refreshInstances(),
    ]);
  }
}
