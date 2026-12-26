/**
 * TASK-484 (R10-D) + TASK-502 (R11-M) — real Undo/Redo verification
 * over the exact current WASM artifact.
 *
 * TASK-465/467 recorded that `__editorTest__.undo()` threw
 * `RuntimeError: unreachable` even on an empty log, before the lazy
 * `Instant` fix of TASK-456 (61163f7, scene_session.rs
 * write_back_focus). This spec re-runs the five operations on the
 * current artifact through the real bridge (`undo`/`redo` on
 * `__editorTest__`) and asserts, per operation and per step
 * (dispatch / undo / redo), the FULL document snapshot, the exact
 * scene-revision token, the exact operation-log state
 * (size/cursor/can_undo/can_redo/dirty) and DOM focus:
 *   1. empty history: undo/redo fail with the exact typed causes
 *      of TASK-481 and change nothing (document, revision, log,
 *      focus all identical before/after);
 *   2. entity creation (alta): undo restores the pre-dispatch
 *      document exactly, redo restores the post-dispatch document
 *      exactly (TASK-491 byte-exact reconstruction class);
 *   3. field change (SetComponentField on editor.Name): same exact
 *      round trip;
 *   4. logic-link change (SetComponentField on
 *      editor.LogicBinding asset_id): same exact round trip;
 *   5. reparent (ReparentEntity): same exact round trip.
 *   6. attributed envelopes (TASK-509): `undo_operation` /
 *      `redo_operation` carry each operation's OWN snapshot,
 *      revision and log; the empty-history failure rides typed
 *      (`nothing_to_undo`, applied=false) and changes nothing.
 *
 * Revision tokens are monotonic (`"{n}:{scene_id}"`): every applied
 * step (dispatch, undo, redo) advances n by exactly 1 — no skipped
 * or missing bumps — and the empty-history failures advance it by
 * 0. Removing a revision/log update in the bridge therefore fails
 * the corresponding step even when the document looks right.
 * Bridge reads are never swallowed: a trap, bad JSON or malformed
 * revision/log/snapshot shape fails the test immediately (the old
 * helper turned read errors into `{error}` objects that passed
 * silently). The loaded scene is awaited by postcondition
 * (polled snapshot ids), never by a fixed sleep.
 *
 * Every bridge undo/redo call is wrapped so a trap surfaces as
 * `{ok:false, error:"<exact>"}` in the TASK484[...] log lines
 * instead of an opaque Playwright failure (AC3 evidence).
 *
 * TASK-514 (R12-K): the suite additionally proves — once per
 * cohort/server in `beforeAll`, never at collection — that the
 * WASM bytes the server actually serves are the artifact of THIS
 * checkout. Expected identity (disk sha256/bytes of
 * `src/wasm/editor_application_bg.wasm`, cross-checked against
 * the `.pipeline-stamp` packaging receipt) is compared with the
 * sha256/bytes recomputed over `GET <baseURL>/src/wasm/...`, the
 * URL the glue instantiates in the browser; the full receipt
 * (`TASK484[served-artifact]`: expected, served, match/reasons,
 * git HEAD+tree) is logged before any test runs. A mismatch (e.g.
 * a reused :5173 server from another checkout/copy) fails the
 * suite named, and a missing expected artifact is NOT_RUN —
 * neither can pass as evidence for this revision. The former
 * collection-time disk hash (`TASK484[artifact]`) is gone:
 * `--list` does no WASM I/O and emits clean JSON.
 *
 * Run (own port 53184, shared :5173 untouched):
 *   ./node_modules/.bin/playwright test \
 *     tests/task484-undo-redo-real.spec.ts \
 *     --config=playwright.task484.config.ts
 */
import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import {
  verifyServedWasmOnce,
  type ServedWasmReceipt,
} from "./helpers/servedWasm";

const WASM_LOAD_TIMEOUT = 120_000;
const P = "t484-p";
const C = "t484-c";
const E = "t484-e";
const Q = "t484-q";
const NEW_ID = "t484-new";
const PREV_GRAPH = "t484-prev";
const NEXT_GRAPH = "t484-next";

// Exact typed empty-history causes (TASK-481,
// scene_session::undo_redo_failure_message, verbatim from the
// observed JsValue strings thrown by the wasm bindings).
const EMPTY_UNDO_ERROR = "Nothing to undo — the scene history is empty";
const EMPTY_REDO_ERROR =
  "Nothing to redo — the scene history is at its latest entry";

function log484(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK484[${name}] ` + JSON.stringify(data));
}

type LogState = {
  size: number;
  cursor: number;
  can_undo: boolean;
  can_redo: boolean;
  dirty: boolean;
};

type SnapComponent = {
  type_id: string;
  values?: Record<string, unknown>;
};

type SnapEntity = {
  id: string;
  local_id?: string;
  name?: string;
  parent?: string | null;
  components?: SnapComponent[];
};

type SnapDoc = {
  version: string;
  scene_id: string;
  name: string;
  entities: SnapEntity[];
};

type BridgeState = {
  snapshot: unknown;
  revision: string;
  log: LogState;
  focusedTestId: string | null;
};

const EMPTY_LOG: LogState = {
  size: 0, cursor: -1, can_undo: false, can_redo: false, dirty: true,
};
const LOG_AFTER_DISPATCH: LogState = {
  size: 1, cursor: 0, can_undo: true, can_redo: false, dirty: true,
};
const LOG_AFTER_UNDO: LogState = {
  size: 1, cursor: -1, can_undo: false, can_redo: true, dirty: true,
};

/** Exact expected revision token `delta` applied steps after base. */
function revisionAt(baseRevision: string, delta: number): string {
  const m = /^(\d+):(.*)$/.exec(baseRevision);
  if (!m) throw new Error(`malformed base revision token: ${baseRevision}`);
  return `${Number(m[1]) + delta}:${m[2]}`;
}

function docOf(state: BridgeState): SnapDoc {
  const entities = (state.snapshot as SnapDoc | null)?.entities;
  if (!Array.isArray(entities)) {
    throw new Error(
      `bridge read failed: scene snapshot has no entities array: ${JSON.stringify(state.snapshot)?.slice(0, 200)}`,
    );
  }
  return state.snapshot as SnapDoc;
}

function idsOf(state: BridgeState): string[] {
  return docOf(state).entities.map((e) => e.id);
}

function parentOf(state: BridgeState, id: string): string | null {
  return docOf(state).entities.find((e) => e.id === id)?.parent ?? null;
}

function nameOfE(state: BridgeState): string | null {
  const ent = docOf(state).entities.find((e) => e.id === E);
  const comp = ent?.components?.find((c) => c.type_id === "editor.Name");
  return (comp?.values?.name as string | undefined) ?? null;
}

function bindingOfE(state: BridgeState): unknown {
  const ent = docOf(state).entities.find((e) => e.id === E);
  const comp = ent?.components?.find((c) => c.type_id === "editor.LogicBinding");
  return comp?.values ?? null;
}

/** Deep clone of the base document with one mutation applied. */
function mutatedBaseDoc(
  base: BridgeState,
  mutate: (doc: SnapDoc) => void,
): unknown {
  const doc = JSON.parse(JSON.stringify(docOf(base))) as SnapDoc;
  mutate(doc);
  return doc;
}

/**
 * Assert one full step: exact document (deep equality over the
 * whole snapshot — entity/component order included), exact
 * revision token, exact log state, and exact DOM focus when given.
 */
function expectState(
  actual: BridgeState,
  expected: {
    label: string;
    doc: unknown;
    revision: string;
    log: LogState;
    focusedTestId?: string;
  },
): void {
  expect(actual.snapshot, `${expected.label}: full document`).toEqual(
    expected.doc,
  );
  expect(actual.revision, `${expected.label}: scene revision token`).toBe(
    expected.revision,
  );
  expect(actual.log, `${expected.label}: operation log`).toEqual(
    expected.log,
  );
  if (expected.focusedTestId !== undefined) {
    expect(actual.focusedTestId, `${expected.label}: DOM focus`).toBe(
      expected.focusedTestId,
    );
  }
}

async function loadScene(page: Page, sceneId: string): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.waitForFunction(
    () =>
      typeof (window as any).__editorTest__.load_scene_json === "function" &&
      typeof (window as any).__editorTest__.dispatch_command === "function" &&
      typeof (window as any).__editorTest__.undo === "function" &&
      typeof (window as any).__editorTest__.redo === "function",
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.evaluate(
    (args) =>
      (window as any).__editorTest__.load_scene_json(JSON.stringify(args)),
    {
      version: "0.1",
      scene_id: sceneId,
      name: "TASK-484 undo/redo probe",
      entities: [
        { id: P, name: "T484 Parent", parent: null, components: [] },
        { id: C, name: "T484 Child", parent: P, components: [] },
        {
          id: E,
          name: "OriginalName",
          parent: null,
          components: [
            { type_id: "editor.Name", values: { name: "OriginalName" } },
            {
              type_id: "editor.LogicBinding",
              values: { asset_id: PREV_GRAPH, version: 1 },
            },
          ],
        },
        { id: Q, name: "T484 OtherRoot", parent: null, components: [] },
      ],
    },
  );
  // Postcondition instead of the old fixed 600 ms sleep (TASK-502
  // AC3): the loaded document is observable through the bridge with
  // exactly the four probe entities, in order.
  await expect
    .poll(async () => idsOf(await bridgeState(page)), {
      timeout: 10_000,
      message: "loaded scene snapshot ids",
    })
    .toEqual([P, C, E, Q]);
  await expect(
    page.locator(`[data-testid="hierarchy-entity-${E}"]`),
  ).toBeVisible({ timeout: 10_000 });
}

/**
 * Read the full bridge state. Any failure here (trap inside the
 * page, unparseable JSON, malformed revision/log/snapshot shape)
 * throws and fails the test — reads are never converted into
 * `{error}` objects (TASK-502 AC1).
 */
async function bridgeState(page: Page): Promise<BridgeState> {
  const raw = await page.evaluate(() => {
    const t: any = (window as any).__editorTest__;
    const parse = (v: unknown) =>
      typeof v === "string" ? JSON.parse(v) : v;
    return {
      snapshot: parse(t.get_scene_snapshot()),
      revision: t.get_scene_revision(),
      log: parse(t.get_log_state()),
      focusedTestId:
        (document.activeElement as HTMLElement | null)?.dataset?.testid ??
        null,
    };
  });
  if (typeof raw.revision !== "string" || !/^\d+:/.test(raw.revision)) {
    throw new Error(
      `bridge read failed: malformed scene revision ${JSON.stringify(raw.revision)}`,
    );
  }
  const log = raw.log as LogState | null;
  if (
    !log ||
    typeof log.size !== "number" ||
    typeof log.cursor !== "number" ||
    typeof log.can_undo !== "boolean" ||
    typeof log.can_redo !== "boolean" ||
    typeof log.dirty !== "boolean"
  ) {
    throw new Error(
      `bridge read failed: malformed operation log ${JSON.stringify(raw.log)}`,
    );
  }
  const state: BridgeState = {
    snapshot: raw.snapshot,
    revision: raw.revision,
    log,
    focusedTestId: raw.focusedTestId ?? null,
  };
  docOf(state); // validates the snapshot shape; throws on failure
  return state;
}

type BridgeCallResult = { ok: boolean; error?: string; snapshot?: unknown };

async function bridgeCall(
  page: Page,
  op: "undo" | "redo",
): Promise<BridgeCallResult> {
  return page.evaluate((operation) => {
    try {
      const raw = (window as any).__editorTest__[operation]();
      return {
        ok: true,
        snapshot: typeof raw === "string" ? JSON.parse(raw) : raw,
      };
    } catch (err) {
      // wasm_bindgen throws the JsValue string itself for the typed
      // failures (TASK-481); Error-shaped throws keep `name: message`.
      return {
        ok: false,
        error:
          typeof err === "string"
            ? err
            : `${(err as Error)?.name ?? "Error"}: ${(err as Error)?.message ?? String(err)}`,
      };
    }
  }, op) as unknown as Promise<BridgeCallResult>;
}

/**
 * TASK-509: call the attributed operation export. The envelope
 * never throws — failures ride it typed — so a missing export on
 * a stale artifact surfaces as a thrown TypeError here and fails
 * the test loudly instead of passing on the legacy lane.
 */
async function bridgeOperation(
  page: Page,
  op: "undo_operation" | "redo_operation",
): Promise<Record<string, unknown>> {
  return page.evaluate((operation) => {
    const raw = (window as any).__editorTest__[operation]();
    return (typeof raw === "string" ? JSON.parse(raw) : raw) as Record<
      string,
      unknown
    >;
  }, op) as unknown as Promise<Record<string, unknown>>;
}

async function dispatch(page: Page, command: unknown): Promise<void> {
  await page.evaluate((cmd) => {
    (window as any).__editorTest__.dispatch_command(
      JSON.stringify({
        command: cmd,
        metadata: { authorship: "test", timestamp: 0 },
      }),
    );
  }, command);
}

async function focusRow(page: Page, id: string): Promise<void> {
  await page.locator(`[data-testid="hierarchy-entity-${id}"]`).focus();
  await expect(
    page.locator(`[data-testid="hierarchy-entity-${id}"]`),
  ).toBeFocused({ timeout: 5_000 });
}

test.describe("TASK-484 real Undo/Redo over current WASM artifact", { tag: ["@domain"] }, () => {
  // TASK-514 (R12-K): verify ONCE per cohort/server (this hook,
  // memoised in the helper) that the bytes served at baseURL are
  // this checkout's packaged artifact. Collection above stays
  // I/O-free; `--list` never reaches this hook. A reused server
  // serving another checkout's WASM fails here, named, before any
  // undo/redo evidence is produced.
  let servedReceipt: ServedWasmReceipt;
  test.beforeAll(async ({ baseURL }) => {
    const origin = baseURL ?? "http://localhost:5173";
    servedReceipt = await verifyServedWasmOnce(origin);
    log484(
      "served-artifact",
      servedReceipt as unknown as Record<string, unknown>,
    );
    expect(
      servedReceipt.expected.present,
      `TASK-514 NOT_RUN: expected WASM artifact missing under this checkout; served evidence cannot be attributed: ${JSON.stringify(servedReceipt.reasons)}`,
    ).toBe(true);
    expect(
      servedReceipt.match,
      `TASK-514 served WASM identity mismatch (served artifact is not this checkout's artifact): ${servedReceipt.reasons.join("; ")}`,
    ).toBe(true);
  });

  test("empty history: undo and redo fail with exact typed causes and change nothing", async ({ page }) => {
    await loadScene(page, "task484-empty");
    await focusRow(page, P);
    const base = await bridgeState(page);
    expect(base.log, "empty: base log").toEqual(EMPTY_LOG);
    expect(base.revision).toMatch(/^(\d+):task484-empty$/);
    log484("empty-before", { log: base.log, revision: base.revision, ids: idsOf(base) });

    const undoRes = await bridgeCall(page, "undo");
    log484("empty-undo", undoRes);
    expect(undoRes.ok, `undo on empty history must fail typed, not trap: ${undoRes.error}`).toBe(false);
    expect(undoRes.error).toBe(EMPTY_UNDO_ERROR);
    expectState(await bridgeState(page), {
      label: "empty after undo",
      doc: base.snapshot,
      revision: base.revision,
      log: EMPTY_LOG,
      focusedTestId: `hierarchy-entity-${P}`,
    });

    const redoRes = await bridgeCall(page, "redo");
    log484("empty-redo", redoRes);
    expect(redoRes.ok, `redo on empty history must fail typed, not trap: ${redoRes.error}`).toBe(false);
    expect(redoRes.error).toBe(EMPTY_REDO_ERROR);
    expectState(await bridgeState(page), {
      label: "empty after redo",
      doc: base.snapshot,
      revision: base.revision,
      log: EMPTY_LOG,
      focusedTestId: `hierarchy-entity-${P}`,
    });
    log484("empty-after", { revision: base.revision, log: EMPTY_LOG });
  });

  test("alta: undo removes the created entity, redo restores it", async ({ page }) => {
    await loadScene(page, "task484-create");
    const base = await bridgeState(page);
    expect(base.log, "alta: base log").toEqual(EMPTY_LOG);
    const afterCreateDoc = mutatedBaseDoc(base, (doc) => {
      doc.entities.push({
        id: NEW_ID,
        local_id: NEW_ID,
        name: "T484 New",
        components: [
          { type_id: "editor.Name", values: { name: "T484 New" } },
        ],
      });
    });

    await dispatch(page, {
      type: "CreateEntity",
      id: NEW_ID,
      name: "T484 New",
      components: [{ type_id: "editor.Name", values: { name: "T484 New" } }],
    });
    const afterCreate = await bridgeState(page);
    expect(idsOf(afterCreate)).toContain(NEW_ID);
    expectState(afterCreate, {
      label: "alta after create",
      doc: afterCreateDoc,
      revision: revisionAt(base.revision, 1),
      log: LOG_AFTER_DISPATCH,
    });
    log484("create-after", { log: afterCreate.log, revision: afterCreate.revision, baseRevision: base.revision });

    await focusRow(page, P);
    const undoRes = await bridgeCall(page, "undo");
    log484("create-undo", { ok: undoRes.ok, error: undoRes.error });
    expect(undoRes.ok, `undo after CreateEntity trapped: ${undoRes.error}`).toBe(true);
    expect(undoRes.snapshot, "alta undo: returned snapshot").toEqual(base.snapshot);
    const afterUndo = await bridgeState(page);
    expect(idsOf(afterUndo)).not.toContain(NEW_ID);
    expectState(afterUndo, {
      label: "alta after undo",
      doc: base.snapshot,
      revision: revisionAt(base.revision, 2),
      log: LOG_AFTER_UNDO,
      focusedTestId: `hierarchy-entity-${P}`,
    });

    const redoRes = await bridgeCall(page, "redo");
    log484("create-redo", { ok: redoRes.ok, error: redoRes.error });
    expect(redoRes.ok, `redo after undo-CreateEntity trapped: ${redoRes.error}`).toBe(true);
    expect(redoRes.snapshot, "alta redo: returned snapshot").toEqual(afterCreateDoc);
    const afterRedo = await bridgeState(page);
    expect(idsOf(afterRedo)).toContain(NEW_ID);
    expectState(afterRedo, {
      label: "alta after redo",
      doc: afterCreateDoc,
      revision: revisionAt(base.revision, 3),
      log: LOG_AFTER_DISPATCH,
      focusedTestId: `hierarchy-entity-${P}`,
    });
    log484("create-after-redo", { log: afterRedo.log, revision: afterRedo.revision });
  });

  test("campo: undo restores field value, redo reapplies it", async ({ page }) => {
    await loadScene(page, "task484-field");
    const base = await bridgeState(page);
    expect(base.log, "campo: base log").toEqual(EMPTY_LOG);
    expect(nameOfE(base)).toBe("OriginalName");
    const afterChangeDoc = mutatedBaseDoc(base, (doc) => {
      const ent = doc.entities.find((e) => e.id === E);
      const comp = ent?.components?.find((c) => c.type_id === "editor.Name");
      if (comp?.values) comp.values.name = "ChangedName";
    });

    await dispatch(page, {
      type: "SetComponentField",
      entity_id: E,
      type_id: "editor.Name",
      field_path: "name",
      value: "ChangedName",
    });
    const afterChange = await bridgeState(page);
    expect(nameOfE(afterChange)).toBe("ChangedName");
    expectState(afterChange, {
      label: "campo after change",
      doc: afterChangeDoc,
      revision: revisionAt(base.revision, 1),
      log: LOG_AFTER_DISPATCH,
    });

    await focusRow(page, E);
    const undoRes = await bridgeCall(page, "undo");
    log484("field-undo", { ok: undoRes.ok, error: undoRes.error });
    expect(undoRes.ok, `undo after SetComponentField trapped: ${undoRes.error}`).toBe(true);
    expect(undoRes.snapshot, "campo undo: returned snapshot").toEqual(base.snapshot);
    const afterUndo = await bridgeState(page);
    expect(nameOfE(afterUndo)).toBe("OriginalName");
    expectState(afterUndo, {
      label: "campo after undo",
      doc: base.snapshot,
      revision: revisionAt(base.revision, 2),
      log: LOG_AFTER_UNDO,
      focusedTestId: `hierarchy-entity-${E}`,
    });

    const redoRes = await bridgeCall(page, "redo");
    log484("field-redo", { ok: redoRes.ok, error: redoRes.error });
    expect(redoRes.ok, `redo after undo-SetComponentField trapped: ${redoRes.error}`).toBe(true);
    expect(redoRes.snapshot, "campo redo: returned snapshot").toEqual(afterChangeDoc);
    const afterRedo = await bridgeState(page);
    expect(nameOfE(afterRedo)).toBe("ChangedName");
    expectState(afterRedo, {
      label: "campo after redo",
      doc: afterChangeDoc,
      revision: revisionAt(base.revision, 3),
      log: LOG_AFTER_DISPATCH,
      focusedTestId: `hierarchy-entity-${E}`,
    });
  });

  test("enlace lógico: undo restores asset_id, redo reapplies it", async ({ page }) => {
    await loadScene(page, "task484-link");
    const base = await bridgeState(page);
    expect(base.log, "enlace: base log").toEqual(EMPTY_LOG);
    expect(bindingOfE(base)).toEqual({ asset_id: PREV_GRAPH, version: 1 });
    const afterChangeDoc = mutatedBaseDoc(base, (doc) => {
      const ent = doc.entities.find((e) => e.id === E);
      const comp = ent?.components?.find(
        (c) => c.type_id === "editor.LogicBinding",
      );
      if (comp?.values) comp.values.asset_id = NEXT_GRAPH;
    });

    await dispatch(page, {
      type: "SetComponentField",
      entity_id: E,
      type_id: "editor.LogicBinding",
      field_path: "asset_id",
      value: NEXT_GRAPH,
    });
    const afterChange = await bridgeState(page);
    expect(bindingOfE(afterChange)).toEqual({ asset_id: NEXT_GRAPH, version: 1 });
    expectState(afterChange, {
      label: "enlace after change",
      doc: afterChangeDoc,
      revision: revisionAt(base.revision, 1),
      log: LOG_AFTER_DISPATCH,
    });

    await focusRow(page, E);
    const undoRes = await bridgeCall(page, "undo");
    log484("link-undo", { ok: undoRes.ok, error: undoRes.error });
    expect(undoRes.ok, `undo after logic-link change trapped: ${undoRes.error}`).toBe(true);
    expect(undoRes.snapshot, "enlace undo: returned snapshot").toEqual(base.snapshot);
    const afterUndo = await bridgeState(page);
    expect(bindingOfE(afterUndo)).toEqual({ asset_id: PREV_GRAPH, version: 1 });
    expectState(afterUndo, {
      label: "enlace after undo",
      doc: base.snapshot,
      revision: revisionAt(base.revision, 2),
      log: LOG_AFTER_UNDO,
      focusedTestId: `hierarchy-entity-${E}`,
    });

    const redoRes = await bridgeCall(page, "redo");
    log484("link-redo", { ok: redoRes.ok, error: redoRes.error });
    expect(redoRes.ok, `redo after undo-link-change trapped: ${redoRes.error}`).toBe(true);
    expect(redoRes.snapshot, "enlace redo: returned snapshot").toEqual(afterChangeDoc);
    const afterRedo = await bridgeState(page);
    expect(bindingOfE(afterRedo)).toEqual({ asset_id: NEXT_GRAPH, version: 1 });
    expectState(afterRedo, {
      label: "enlace after redo",
      doc: afterChangeDoc,
      revision: revisionAt(base.revision, 3),
      log: LOG_AFTER_DISPATCH,
      focusedTestId: `hierarchy-entity-${E}`,
    });
  });

  test("reparentado: undo restores parent, redo reapplies the move", async ({ page }) => {
    await loadScene(page, "task484-reparent");
    const base = await bridgeState(page);
    expect(base.log, "reparentado: base log").toEqual(EMPTY_LOG);
    expect(parentOf(base, C)).toBe(P);
    const afterMoveDoc = mutatedBaseDoc(base, (doc) => {
      const ent = doc.entities.find((e) => e.id === C);
      if (ent) ent.parent = Q;
    });

    await dispatch(page, {
      type: "ReparentEntity",
      entity_id: C,
      old_parent: P,
      new_parent: Q,
    });
    const afterMove = await bridgeState(page);
    expect(parentOf(afterMove, C)).toBe(Q);
    expectState(afterMove, {
      label: "reparentado after move",
      doc: afterMoveDoc,
      revision: revisionAt(base.revision, 1),
      log: LOG_AFTER_DISPATCH,
    });

    await focusRow(page, C);
    const undoRes = await bridgeCall(page, "undo");
    log484("reparent-undo", { ok: undoRes.ok, error: undoRes.error });
    expect(undoRes.ok, `undo after ReparentEntity trapped: ${undoRes.error}`).toBe(true);
    expect(undoRes.snapshot, "reparentado undo: returned snapshot").toEqual(base.snapshot);
    const afterUndo = await bridgeState(page);
    expect(parentOf(afterUndo, C)).toBe(P);
    expectState(afterUndo, {
      label: "reparentado after undo",
      doc: base.snapshot,
      revision: revisionAt(base.revision, 2),
      log: LOG_AFTER_UNDO,
      focusedTestId: `hierarchy-entity-${C}`,
    });

    const redoRes = await bridgeCall(page, "redo");
    log484("reparent-redo", { ok: redoRes.ok, error: redoRes.error });
    expect(redoRes.ok, `redo after undo-ReparentEntity trapped: ${redoRes.error}`).toBe(true);
    expect(redoRes.snapshot, "reparentado redo: returned snapshot").toEqual(afterMoveDoc);
    const afterRedo = await bridgeState(page);
    expect(parentOf(afterRedo, C)).toBe(Q);
    expectState(afterRedo, {
      label: "reparentado after redo",
      doc: afterMoveDoc,
      revision: revisionAt(base.revision, 3),
      log: LOG_AFTER_DISPATCH,
      focusedTestId: `hierarchy-entity-${C}`,
    });
  });

  // TASK-509 (AC3): the attributed envelopes carry the operation's
  // OWN snapshot/revision/log — the empty-history diagnosis rides
  // typed (`nothing_to_undo`, applied=false) and changes nothing,
  // and a create round-trip through undo_operation/redo_operation
  // lands on exactly the documents/revisions/logs the legacy
  // witnesses above already pin, with DOM focus untouched.
  test("atribuidos: undo_operation/redo_operation acreditam su propia operación", async ({ page }) => {
    await loadScene(page, "task484-attributed");
    await focusRow(page, P);
    const base = await bridgeState(page);
    expect(base.log, "atribuido: base log").toEqual(EMPTY_LOG);

    const emptyUndo = await bridgeOperation(page, "undo_operation");
    log484("attributed-empty-undo", emptyUndo);
    expect(emptyUndo.outcome, "empty undo envelope outcome").toBe("failed");
    expect(emptyUndo.code, "empty undo envelope code").toBe("nothing_to_undo");
    expect(emptyUndo.applied, "empty undo envelope applied").toBe(false);
    expect(emptyUndo.message, "empty undo envelope message").toBe(EMPTY_UNDO_ERROR);
    expectState(await bridgeState(page), {
      label: "atribuido empty after undo_operation",
      doc: base.snapshot,
      revision: base.revision,
      log: EMPTY_LOG,
      focusedTestId: `hierarchy-entity-${P}`,
    });

    const afterCreateDoc = mutatedBaseDoc(base, (doc) => {
      doc.entities.push({
        id: NEW_ID,
        local_id: NEW_ID,
        name: "T484 New",
        components: [
          { type_id: "editor.Name", values: { name: "T484 New" } },
        ],
      });
    });
    await dispatch(page, {
      type: "CreateEntity",
      id: NEW_ID,
      name: "T484 New",
      components: [{ type_id: "editor.Name", values: { name: "T484 New" } }],
    });

    const undoEnv = await bridgeOperation(page, "undo_operation");
    log484("attributed-undo", {
      outcome: undoEnv.outcome,
      revision: undoEnv.revision,
      log: undoEnv.log,
    });
    expect(undoEnv.outcome, "undo envelope outcome").toBe("applied");
    expect(undoEnv.snapshot, "undo envelope snapshot is its own").toEqual(base.snapshot);
    expect(undoEnv.revision, "undo envelope revision is its own").toBe(
      revisionAt(base.revision, 2),
    );
    expect(undoEnv.log, "undo envelope log is its own").toEqual(LOG_AFTER_UNDO);
    expectState(await bridgeState(page), {
      label: "atribuido after undo_operation",
      doc: base.snapshot,
      revision: revisionAt(base.revision, 2),
      log: LOG_AFTER_UNDO,
      focusedTestId: `hierarchy-entity-${P}`,
    });

    const redoEnv = await bridgeOperation(page, "redo_operation");
    log484("attributed-redo", {
      outcome: redoEnv.outcome,
      revision: redoEnv.revision,
      log: redoEnv.log,
    });
    expect(redoEnv.outcome, "redo envelope outcome").toBe("applied");
    expect(redoEnv.snapshot, "redo envelope snapshot is its own").toEqual(afterCreateDoc);
    expect(redoEnv.revision, "redo envelope revision is its own").toBe(
      revisionAt(base.revision, 3),
    );
    expect(redoEnv.log, "redo envelope log is its own").toEqual(LOG_AFTER_DISPATCH);
    expectState(await bridgeState(page), {
      label: "atribuido after redo_operation",
      doc: afterCreateDoc,
      revision: revisionAt(base.revision, 3),
      log: LOG_AFTER_DISPATCH,
      focusedTestId: `hierarchy-entity-${P}`,
    });
  });
});
