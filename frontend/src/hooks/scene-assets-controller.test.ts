/**
 * Headless node proof for per-resource scene-asset refresh state
 * (TASK-473, R9-E). Compiled and run by the shared TASK-403 Node
 * runner (`node tools/pipeline-inventory/node-proofs.mjs`), same
 * harness as `scene-state-controller.test.ts`.
 *
 * What is real: `SceneAssetsController` — the exact logic
 * `useSceneAssets` wires to React via `useSyncExternalStore` (no
 * replica). What is simulated: the three reads (gateway catalog,
 * log state, scene instances) as manually settled deferred
 * promises, so completion order is fully controlled.
 *
 * Scenarios (AC #1/#2/#3):
 * - all six completion orders with the catalog failed and the other
 *   two reads valid produce the same diagnostic: catalog slot holds
 *   the cause, the other slots are null, last good entries kept
 *   (the old shared-`error` defect made this order-dependent)
 * - a failure keeps the last good value of its own resource only
 * - recovery clears only the recovered resource's slot (catalog
 *   success does not clear a logState or document diagnostic)
 * - the catalog is consumed in the gateway's normalized shape and
 *   `{ ok: false }` errors surface verbatim (no reinterpretation)
 * - a stale (older) response never overwrites a newer one, for
 *   successes and failures alike; `invalidate()` drops in-flight work
 * - identical refreshes publish no new snapshot (no extra render);
 *   a changed payload publishes exactly once per settled read
 * - the benign "No scene loaded" instances rejection stays neutral
 */

import type {
  AssetLogState,
  SceneAssetCatalogEntry,
  SceneInstance,
} from "../services/scene-assets";
import type {
  ReadResult,
  SceneAssetCatalogSnapshot,
} from "../services/EditorGateway";
import { SceneAssetsController } from "./scene-assets-controller";

// ── tiny assertion helpers (same pattern as bridge-call.test.ts) ───────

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

// ── deferred reads ─────────────────────────────────────────────────────

interface Deferred<T> {
  promise: Promise<T>;
  resolve: (value: T) => void;
  reject: (cause: unknown) => void;
}

function deferred<T>(): Deferred<T> {
  let resolve!: (value: T) => void;
  let reject!: (cause: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

type CatalogResult = ReadResult<SceneAssetCatalogSnapshot>;

/** Fake reads: every call queues one deferred the test settles by hand. */
class FakeReads {
  readonly catalog: Deferred<CatalogResult>[] = [];
  readonly logState: Deferred<AssetLogState>[] = [];
  readonly instances: Deferred<Record<string, SceneInstance>>[] = [];

  readonly deps = {
    fetchCatalog: (): Promise<CatalogResult> => {
      const d = deferred<CatalogResult>();
      this.catalog.push(d);
      return d.promise;
    },
    fetchLogState: (): Promise<AssetLogState> => {
      const d = deferred<AssetLogState>();
      this.logState.push(d);
      return d.promise;
    },
    fetchInstances: (): Promise<Record<string, SceneInstance>> => {
      const d = deferred<Record<string, SceneInstance>>();
      this.instances.push(d);
      return d.promise;
    },
  };

  lastCatalog(): Deferred<CatalogResult> {
    return this.catalog[this.catalog.length - 1];
  }
  lastLogState(): Deferred<AssetLogState> {
    return this.logState[this.logState.length - 1];
  }
  lastInstances(): Deferred<Record<string, SceneInstance>> {
    return this.instances[this.instances.length - 1];
  }
}

const tick = (): Promise<void> => new Promise((r) => setTimeout(r, 0));

function entry(id: string, version = 1): SceneAssetCatalogEntry {
  return {
    asset_id: id,
    logical_path: `scenes/${id}`,
    role: "level",
    current_version: version,
  } as SceneAssetCatalogEntry;
}

function catalogOk(entries: SceneAssetCatalogEntry[]): CatalogResult {
  // Gateway-normalized shape: consumption must take entries verbatim.
  return { ok: true, value: { entries, warnings: [] } };
}

const LOG_A: AssetLogState = {
  size: 3,
  can_undo: true,
  can_redo: false,
  cursor: 3,
  dirty: false,
};
const LOG_B: AssetLogState = { ...LOG_A, size: 4, cursor: 4, dirty: true };

function instance(id: string): SceneInstance {
  return {
    instance_id: id,
    asset_ref: "a1",
    asset_version_seen: 1,
    id_map: {},
    instance_components: [],
    component_overrides: [],
    orphaned_component_overrides: [],
  };
}

/** Seed a controller with one fully successful refresh; returns it. */
async function seededController(): Promise<{
  controller: SceneAssetsController;
  reads: FakeReads;
}> {
  const reads = new FakeReads();
  const controller = new SceneAssetsController(reads.deps);
  const done = controller.refresh();
  reads.lastCatalog().resolve(catalogOk([entry("a1")]));
  reads.lastLogState().resolve(LOG_A);
  reads.lastInstances().resolve({ i1: instance("i1") });
  await done;
  return { controller, reads };
}

// ── AC#1: the six completion orders produce the same diagnostic ────────

type Resource = "catalog" | "logState" | "instances";

function permutations(items: Resource[]): Resource[][] {
  if (items.length <= 1) return [items];
  const out: Resource[][] = [];
  for (let i = 0; i < items.length; i += 1) {
    const rest = [...items.slice(0, i), ...items.slice(i + 1)];
    for (const tail of permutations(rest)) out.push([items[i], ...tail]);
  }
  return out;
}

async function proofSixOrders(): Promise<void> {
  const orders = permutations(["catalog", "logState", "instances"]);
  check(orders.length === 6, "six completion orders enumerated");

  for (const order of orders) {
    const { controller, reads } = await seededController();
    const done = controller.refresh();
    const settle: Record<Resource, () => void> = {
      catalog: () =>
        reads.lastCatalog().resolve({ ok: false, error: "catalog boom" }),
      logState: () => reads.lastLogState().resolve(LOG_B),
      instances: () => reads.lastInstances().resolve({ i2: instance("i2") }),
    };
    for (const resource of order) {
      settle[resource]();
      await tick();
    }
    await done;

    const snap = controller.getSnapshot();
    const label = `order ${order.join(">")}`;
    eq(
      snap.errors.catalog,
      "catalog boom",
      `${label}: catalog diagnostic kept`,
    );
    eq(snap.errors.logState, null, `${label}: logState slot stays null`);
    eq(snap.errors.instances, null, `${label}: instances slot stays null`);
    eq(
      snap.entries.map((e) => e.asset_id),
      ["a1"],
      `${label}: last good catalog kept`,
    );
    eq(snap.logState.size, 4, `${label}: valid logState read applied`);
    eq(
      Object.keys(snap.instances),
      ["i2"],
      `${label}: valid instances read applied`,
    );
  }
}

// ── AC#2: recovery clears only the recovered resource ──────────────────

async function proofRecoveryByResource(): Promise<void> {
  const { controller, reads } = await seededController();

  // Catalog + logState both fail.
  let done = controller.refresh();
  reads.lastCatalog().resolve({ ok: false, error: "catalog boom" });
  reads.lastLogState().reject(new Error("log boom"));
  reads.lastInstances().resolve({ i1: instance("i1") });
  await done;
  eq(controller.getSnapshot().errors.catalog, "catalog boom", "catalog fails");
  eq(controller.getSnapshot().errors.logState, "log boom", "logState fails");
  eq(controller.getSnapshot().logState, LOG_A, "last good logState kept");

  // A document diagnostic is recorded (open() path in the hook).
  controller.recordError("document", "open boom");

  // Only the catalog recovers: its slot clears, others persist.
  done = controller.refreshCatalog();
  reads.lastCatalog().resolve(catalogOk([entry("a1", 2)]));
  await done;
  const snap = controller.getSnapshot();
  eq(snap.errors.catalog, null, "catalog recovery clears catalog slot");
  eq(snap.errors.logState, "log boom", "catalog recovery keeps logState aviso");
  eq(
    snap.errors.document,
    "open boom",
    "catalog recovery keeps document aviso",
  );
  eq(snap.entries[0].current_version, 2, "recovered catalog applied");

  // Now the logState recovers; the document aviso still persists
  // until the document resource itself recovers.
  done = controller.refreshLogState();
  reads.lastLogState().resolve(LOG_B);
  await done;
  eq(
    controller.getSnapshot().errors.logState,
    null,
    "logState recovery clears its slot",
  );
  eq(
    controller.getSnapshot().errors.document,
    "open boom",
    "document aviso survives logState recovery",
  );
  controller.recordError("document", null);
  eq(
    controller.getSnapshot().errors.document,
    null,
    "document recovery clears its slot",
  );
}

// ── catalog thrown / verbatim gateway error ────────────────────────────

async function proofCatalogErrorShapes(): Promise<void> {
  const { controller, reads } = await seededController();

  let done = controller.refreshCatalog();
  reads.lastCatalog().reject(new Error("bridge exploded"));
  await done;
  eq(
    controller.getSnapshot().errors.catalog,
    "bridge exploded",
    "thrown catalog error surfaces its message",
  );
  eq(
    controller.getSnapshot().entries.map((e) => e.asset_id),
    ["a1"],
    "thrown catalog error keeps last good entries",
  );

  done = controller.refreshCatalog();
  reads.lastCatalog().resolve({ ok: false, error: "gateway shape boom" });
  await done;
  eq(
    controller.getSnapshot().errors.catalog,
    "gateway shape boom",
    "gateway error surfaced verbatim",
  );
}

// ── AC#3: stale responses never overwrite; identicals never publish ────

async function proofStaleResponses(): Promise<void> {
  const { controller, reads } = await seededController();

  // Two overlapping catalog reads; the older settles last.
  const older = controller.refreshCatalog();
  const olderDeferred = reads.lastCatalog();
  const newer = controller.refreshCatalog();
  const newerDeferred = reads.lastCatalog();
  newerDeferred.resolve(catalogOk([entry("b2")]));
  await newer;
  olderDeferred.resolve(catalogOk([entry("a1")]));
  await older;
  eq(
    controller.getSnapshot().entries.map((e) => e.asset_id),
    ["b2"],
    "stale catalog success does not overwrite newer",
  );

  // A stale failure arriving after a newer success is also dropped.
  const staleFail = controller.refreshCatalog();
  const staleDeferred = reads.lastCatalog();
  const fresh = controller.refreshCatalog();
  reads.lastCatalog().resolve(catalogOk([entry("c3")]));
  await fresh;
  staleDeferred.resolve({ ok: false, error: "stale boom" });
  await staleFail;
  eq(
    controller.getSnapshot().errors.catalog,
    null,
    "stale catalog failure dropped",
  );
  eq(
    controller.getSnapshot().entries.map((e) => e.asset_id),
    ["c3"],
    "newer catalog kept after stale failure",
  );

  // invalidate() (unmount) drops everything still in flight.
  let notifications = 0;
  const unsubscribe = controller.subscribe(() => {
    notifications += 1;
  });
  const pending = controller.refreshCatalog();
  const pendingDeferred = reads.lastCatalog();
  controller.invalidate();
  pendingDeferred.resolve(catalogOk([entry("z9")]));
  await pending;
  eq(
    notifications,
    0,
    "invalidate drops in-flight response without publishing",
  );
  eq(
    controller.getSnapshot().entries.map((e) => e.asset_id),
    ["c3"],
    "invalidate keeps last published catalog",
  );
  unsubscribe();
}

async function proofIdenticalRefreshesDoNotPublish(): Promise<void> {
  const { controller, reads } = await seededController();

  let notifications = 0;
  controller.subscribe(() => {
    notifications += 1;
  });
  const before = controller.getSnapshot();

  // Deep-equal payloads in fresh objects: nothing may publish.
  let done = controller.refresh();
  reads.lastCatalog().resolve(catalogOk([entry("a1")]));
  reads.lastLogState().resolve({ ...LOG_A });
  reads.lastInstances().resolve({ i1: instance("i1") });
  await done;
  eq(notifications, 0, "identical refresh publishes nothing");
  check(
    controller.getSnapshot() === before,
    "identical refresh keeps snapshot identity",
  );

  // The same failure repeated publishes nothing the second time.
  done = controller.refreshCatalog();
  reads.lastCatalog().resolve({ ok: false, error: "catalog boom" });
  await done;
  eq(notifications, 1, "first catalog failure publishes once");
  done = controller.refreshCatalog();
  reads.lastCatalog().resolve({ ok: false, error: "catalog boom" });
  await done;
  eq(notifications, 1, "repeated identical failure publishes nothing");

  // A genuinely changed payload publishes exactly once.
  done = controller.refreshLogState();
  reads.lastLogState().resolve(LOG_B);
  await done;
  eq(notifications, 2, "changed logState publishes exactly once");
}

// ── benign pre-load instances rejection stays neutral ──────────────────

async function proofNoSceneLoadedNeutral(): Promise<void> {
  const { controller, reads } = await seededController();

  let done = controller.refreshInstances();
  reads.lastInstances().reject(new Error("No scene loaded"));
  await done;
  eq(
    controller.getSnapshot().errors.instances,
    null,
    "No scene loaded sets no diagnostic",
  );
  eq(
    Object.keys(controller.getSnapshot().instances),
    ["i1"],
    "No scene loaded keeps instances",
  );

  done = controller.refreshInstances();
  reads.lastInstances().reject(new Error("instances boom"));
  await done;
  eq(
    controller.getSnapshot().errors.instances,
    "instances boom",
    "real instances failure surfaces",
  );

  done = controller.refreshInstances();
  reads.lastInstances().reject(new Error("No scene loaded"));
  await done;
  eq(
    controller.getSnapshot().errors.instances,
    "instances boom",
    "No scene loaded does not clear a real diagnostic",
  );
}

// ── runner ─────────────────────────────────────────────────────────────

async function main(): Promise<void> {
  await proofSixOrders();
  await proofRecoveryByResource();
  await proofCatalogErrorShapes();
  await proofStaleResponses();
  await proofIdenticalRefreshesDoNotPublish();
  await proofNoSceneLoadedNeutral();
  console.log(
    `SCENE-ASSETS-CONTROLLER NODE PROOF: PASS (${assertions} assertions)`,
  );
}

main().catch((cause: unknown) => {
  console.error(
    cause instanceof Error ? (cause.stack ?? cause.message) : String(cause),
  );
  process.exit(1);
});
