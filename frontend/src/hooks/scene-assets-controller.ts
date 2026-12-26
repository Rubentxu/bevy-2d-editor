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
 * Pre-existing benign condition, preserved from the hook: the
 * instances read runs before any scene is loaded on a fresh page and
 * the bridge rejects with this cause. It is neutral — it neither
 * publishes instances nor touches the instances diagnostic.
 */
const NO_SCENE_LOADED = "No scene loaded";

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
  };
  private readonly seq: Record<SceneAssetRefreshResource, number> = {
    catalog: 0,
    logState: 0,
    instances: 0,
  };
  private readonly listeners = new Set<() => void>();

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
  }

  private publish(next: SceneAssetsSnapshot): void {
    if (next === this.snapshot) return;
    this.snapshot = next;
    for (const listener of [...this.listeners]) listener();
  }

  /** Set/clear one slot; publishes only when that slot actually changes. */
  recordError(resource: SceneAssetResource, message: string | null): void {
    const errors = withError(this.snapshot.errors, resource, message);
    if (errors === this.snapshot.errors) return;
    this.publish({ ...this.snapshot, errors });
  }

  /** Restore the default log state (closing an asset), if changed. */
  resetLogState(): void {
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
    const seq = ++this.seq.logState;
    try {
      const state = await this.deps.fetchLogState();
      if (seq !== this.seq.logState) return;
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
      this.publish({ ...prev, logState, errors });
    } catch (e) {
      if (seq !== this.seq.logState) return;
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
      if (message.includes(NO_SCENE_LOADED)) return; // benign pre-load state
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
