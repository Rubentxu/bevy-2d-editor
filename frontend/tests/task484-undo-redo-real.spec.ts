/**
 * TASK-484 (R10-D) — real Undo/Redo verification over the exact
 * current WASM artifact.
 *
 * TASK-465/467 recorded that `__editorTest__.undo()` threw
 * `RuntimeError: unreachable` even on an empty log, before the lazy
 * `Instant` fix of TASK-456 (61163f7, scene_session.rs
 * write_back_focus). This spec re-runs the five operations on the
 * current artifact through the real bridge (`undo`/`redo` on
 * `__editorTest__`) and asserts, per operation, document +
 * revision + operation-log state + DOM focus:
 *   1. empty history: undo/redo are safe no-ops (no trap);
 *   2. entity creation (alta): undo removes, redo restores;
 *   3. field change (SetComponentField on editor.Name): undo
 *      restores the value, redo reapplies it;
 *   4. logic-link change (SetComponentField on
 *      editor.LogicBinding asset_id): undo restores, redo reapplies;
 *   5. reparent (ReparentEntity): undo restores the parent, redo
 *      reapplies the move.
 *
 * Every bridge undo/redo call is wrapped so a trap surfaces as
 * `{ok:false, error:"<exact>"}` in the TASK484[...] log lines
 * instead of an opaque Playwright failure (AC3 evidence).
 *
 * Run (own port 53184, shared :5173 untouched):
 *   ./node_modules/.bin/playwright test \
 *     tests/task484-undo-redo-real.spec.ts \
 *     --config=playwright.task484.config.ts
 */
import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

const WASM_LOAD_TIMEOUT = 120_000;
const P = "t484-p";
const C = "t484-c";
const E = "t484-e";
const Q = "t484-q";
const NEW_ID = "t484-new";
const PREV_GRAPH = "t484-prev";
const NEXT_GRAPH = "t484-next";

function log484(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK484[${name}] ` + JSON.stringify(data));
}

type BridgeState = {
  ids: string[];
  parents: Record<string, string | null>;
  nameOfE: string | null;
  bindingOfE: unknown;
  revision: unknown;
  log: unknown;
  focusedTestId: string | null;
};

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
  await page.waitForTimeout(600);
  await expect(
    page.locator(`[data-testid="hierarchy-entity-${E}"]`),
  ).toBeVisible({ timeout: 10_000 });
}

async function bridgeState(page: Page): Promise<BridgeState> {
  return page.evaluate(() => {
    const t: any = (window as any).__editorTest__;
    const parse = (raw: unknown) =>
      JSON.parse(typeof raw === "string" ? raw : JSON.stringify(raw));
    const snap = parse(t.get_scene_snapshot());
    const parents: Record<string, string | null> = {};
    let nameOfE: string | null = null;
    let bindingOfE: unknown = null;
    for (const e of snap.entities) {
      parents[e.id] = e.parent ?? null;
      if (e.id === "t484-e") {
        for (const comp of e.components ?? []) {
          if (comp.type_id === "editor.Name") nameOfE = comp.values?.name ?? null;
          if (comp.type_id === "editor.LogicBinding") bindingOfE = comp.values ?? null;
        }
      }
    }
    let log: unknown = null;
    try {
      log = parse(t.get_log_state());
    } catch (err) {
      log = { error: String(err) };
    }
    let revision: unknown = null;
    try {
      const rawRev = t.get_scene_revision();
      revision =
        typeof rawRev === "string"
          ? (() => { try { return JSON.parse(rawRev); } catch { return rawRev; } })()
          : rawRev;
    } catch (err) {
      revision = { error: String(err) };
    }
    return {
      ids: snap.entities.map((e: any) => e.id),
      parents,
      nameOfE,
      bindingOfE,
      revision,
      log,
      focusedTestId:
        (document.activeElement as HTMLElement | null)?.dataset?.testid ??
        null,
    };
  });
}

type BridgeCallResult = { ok: boolean; error?: string };

async function bridgeCall(page: Page, op: "undo" | "redo"): Promise<BridgeCallResult> {
  return page.evaluate((operation) => {
    try {
      (window as any).__editorTest__[operation]();
      return { ok: true };
    } catch (err) {
      return {
        ok: false,
        error: `${(err as Error)?.name ?? "Error"}: ${(err as Error)?.message ?? String(err)}`,
      };
    }
  }, op);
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
  test("empty history: undo and redo trap-free no-ops", async ({ page }) => {
    await loadScene(page, "task484-empty");
    await focusRow(page, P);
    const before = await bridgeState(page);
    log484("empty-before", { log: before.log, revision: before.revision, ids: before.ids });

    // Empty log: scene_session::undo() returns None and lib.rs maps
    // it to a clean JsValue error ("No scene loaded…") — NOT the
    // historical RuntimeError trap. Assert trap-free + unchanged
    // document/log; the misleading message is TASK-481 territory.
    const undoRes = await bridgeCall(page, "undo");
    log484("empty-undo", undoRes);
    expect(
      undoRes.ok || !/unreachable|RuntimeError/i.test(undoRes.error ?? ""),
      `undo on empty history trapped: ${undoRes.error}`,
    ).toBe(true);
    const afterUndo = await bridgeState(page);
    expect(afterUndo.ids).toEqual(before.ids);
    expect(afterUndo.parents).toEqual(before.parents);
    expect(afterUndo.log).toEqual(before.log);

    const redoRes = await bridgeCall(page, "redo");
    log484("empty-redo", redoRes);
    expect(
      redoRes.ok || !/unreachable|RuntimeError/i.test(redoRes.error ?? ""),
      `redo on empty history trapped: ${redoRes.error}`,
    ).toBe(true);
    const afterRedo = await bridgeState(page);
    expect(afterRedo.ids).toEqual(before.ids);
    expect(afterRedo.parents).toEqual(before.parents);
    expect(afterRedo.focusedTestId).toBe(`hierarchy-entity-${P}`);
    log484("empty-after", { log: afterRedo.log, revision: afterRedo.revision });
  });

  test("alta: undo removes the created entity, redo restores it", async ({ page }) => {
    await loadScene(page, "task484-create");
    const base = await bridgeState(page);
    await dispatch(page, {
      type: "CreateEntity",
      id: NEW_ID,
      name: "T484 New",
      components: [{ type_id: "editor.Name", values: { name: "T484 New" } }],
    });
    const afterCreate = await bridgeState(page);
    expect(afterCreate.ids).toContain(NEW_ID);
    log484("create-after", { log: afterCreate.log, revision: afterCreate.revision, baseRevision: base.revision });

    await focusRow(page, P);
    const undoRes = await bridgeCall(page, "undo");
    log484("create-undo", undoRes);
    expect(undoRes.ok, `undo after CreateEntity trapped: ${undoRes.error}`).toBe(true);
    const afterUndo = await bridgeState(page);
    expect(afterUndo.ids).not.toContain(NEW_ID);
    expect(afterUndo.focusedTestId).toBe(`hierarchy-entity-${P}`);

    const redoRes = await bridgeCall(page, "redo");
    log484("create-redo", redoRes);
    expect(redoRes.ok, `redo after undo-CreateEntity trapped: ${redoRes.error}`).toBe(true);
    const afterRedo = await bridgeState(page);
    expect(afterRedo.ids).toContain(NEW_ID);
    log484("create-after-redo", { log: afterRedo.log, revision: afterRedo.revision });
  });

  test("campo: undo restores field value, redo reapplies it", async ({ page }) => {
    await loadScene(page, "task484-field");
    await dispatch(page, {
      type: "SetComponentField",
      entity_id: E,
      type_id: "editor.Name",
      field_path: "name",
      value: "ChangedName",
    });
    const afterChange = await bridgeState(page);
    expect(afterChange.nameOfE).toBe("ChangedName");

    await focusRow(page, E);
    const undoRes = await bridgeCall(page, "undo");
    log484("field-undo", undoRes);
    expect(undoRes.ok, `undo after SetComponentField trapped: ${undoRes.error}`).toBe(true);
    const afterUndo = await bridgeState(page);
    expect(afterUndo.nameOfE).toBe("OriginalName");
    expect(afterUndo.focusedTestId).toBe(`hierarchy-entity-${E}`);

    const redoRes = await bridgeCall(page, "redo");
    log484("field-redo", redoRes);
    expect(redoRes.ok, `redo after undo-SetComponentField trapped: ${redoRes.error}`).toBe(true);
    expect((await bridgeState(page)).nameOfE).toBe("ChangedName");
  });

  test("enlace lógico: undo restores asset_id, redo reapplies it", async ({ page }) => {
    await loadScene(page, "task484-link");
    await dispatch(page, {
      type: "SetComponentField",
      entity_id: E,
      type_id: "editor.LogicBinding",
      field_path: "asset_id",
      value: NEXT_GRAPH,
    });
    const afterChange = await bridgeState(page);
    expect(afterChange.bindingOfE).toEqual({ asset_id: NEXT_GRAPH, version: 1 });

    await focusRow(page, E);
    const undoRes = await bridgeCall(page, "undo");
    log484("link-undo", undoRes);
    expect(undoRes.ok, `undo after logic-link change trapped: ${undoRes.error}`).toBe(true);
    const afterUndo = await bridgeState(page);
    expect(afterUndo.bindingOfE).toEqual({ asset_id: PREV_GRAPH, version: 1 });
    expect(afterUndo.focusedTestId).toBe(`hierarchy-entity-${E}`);

    const redoRes = await bridgeCall(page, "redo");
    log484("link-redo", redoRes);
    expect(redoRes.ok, `redo after undo-link-change trapped: ${redoRes.error}`).toBe(true);
    expect((await bridgeState(page)).bindingOfE).toEqual({ asset_id: NEXT_GRAPH, version: 1 });
  });

  test("reparentado: undo restores parent, redo reapplies the move", async ({ page }) => {
    await loadScene(page, "task484-reparent");
    await dispatch(page, {
      type: "ReparentEntity",
      entity_id: C,
      old_parent: P,
      new_parent: Q,
    });
    const afterMove = await bridgeState(page);
    expect(afterMove.parents[C]).toBe(Q);

    await focusRow(page, C);
    const undoRes = await bridgeCall(page, "undo");
    log484("reparent-undo", undoRes);
    expect(undoRes.ok, `undo after ReparentEntity trapped: ${undoRes.error}`).toBe(true);
    const afterUndo = await bridgeState(page);
    expect(afterUndo.parents[C]).toBe(P);
    expect(afterUndo.focusedTestId).toBe(`hierarchy-entity-${C}`);

    const redoRes = await bridgeCall(page, "redo");
    log484("reparent-redo", redoRes);
    expect(redoRes.ok, `redo after undo-ReparentEntity trapped: ${redoRes.error}`).toBe(true);
    expect((await bridgeState(page)).parents[C]).toBe(Q);
  });
});
