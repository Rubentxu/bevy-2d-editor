import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { dismissOnboardingIfVisible } from "./helpers/canonical-ui";

/**
 * TASK-485 (R10-E) — changing a direct entity's logic link is ONE
 * domain operation.
 *
 * TASK-467 made the Inspector orchestrate several dispatches with
 * rendered-snapshot polling and best-effort compensation. TASK-485
 * moves the operation into the domain: the view issues ONE Batch
 * dispatch (asset_id + version together, or remove+add from an
 * incomplete component, or add when absent) through
 * `onSetLogicBinding`, and confirmation is that operation's own
 * result. The processor applies the batch atomically (snapshot
 * rollback on inner failure — proven in-domain by
 * `processor::tests::test_task485_*`); this spec proves the GUI
 * half over real WASM:
 *
 *  1. Complete binding {PREV, version 3} -> pick NEXT: snapshot
 *     {NEXT, 1}, exactly ONE top-level dispatch (a Batch), the
 *     operation log grows by exactly one entry, no other
 *     component changes, no error toast.
 *  2. Real bridge Undo restores BOTH values {PREV, 3}; Redo
 *     reapplies {NEXT, 1} (TASK-484 witness pattern).
 *  3. Incomplete component {custom: true}: pick NEXT recreates it
 *     in the same single operation, preserving the unrelated key;
 *     Undo/Redo round-trip through the recreated component.
 *  4. No component at all: pick NEXT adds {NEXT, 1} in one entry.
 *  5. Injected dispatch failure on the Batch: exactly one dispatch
 *     attempt (no compensation dispatches from the view), the
 *     honest failure toast, document + history untouched, the
 *     previous binding still visible; after restoring the seam
 *     the same pick succeeds.
 *
 * Config: playwright.task485.config.ts (own port 53185).
 */

const WASM_LOAD_TIMEOUT = 120_000;
const ENTITY_ID = "t485-a";
const PREV_GRAPH = "t485-prev";
const NEXT_GRAPH = "t485-next";
// 1x1 transparent PNG so the fixture Sprite2D asset exists.
const PNG_1X1_B64 =
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8Xw8AAwMCAO+ip1sAAAAASUVORK5CYII=";

function log485(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK485[${name}] ` + JSON.stringify(data));
}

async function boot(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.waitForFunction(
    () => {
      const t = (window as any).__editorTest__;
      return (
        typeof t?.load_scene_json === "function" &&
        typeof t?.create_logic_graph_asset === "function" &&
        typeof t?.list_logic_graph_assets === "function" &&
        typeof t?.dispatch_command === "function" &&
        typeof t?.get_scene_snapshot === "function" &&
        typeof t?.get_log_state === "function" &&
        typeof t?.undo === "function" &&
        typeof t?.redo === "function" &&
        typeof t?.import_asset_file === "function"
      );
    },
    undefined,
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await dismissOnboardingIfVisible(page);
}

/** All editor.LogicBinding values on the entity (count = duplication probe). */
async function snapshotBindings(
  page: Page,
  entityId: string,
): Promise<Array<Record<string, unknown>>> {
  return page.evaluate((id: string) => {
    const raw = (window as any).__editorTest__.get_scene_snapshot();
    const snap = typeof raw === "string" ? JSON.parse(raw) : raw;
    const entity = (snap?.entities ?? []).find((e: any) => e.id === id);
    return (entity?.components ?? [])
      .filter((c: any) => c.type_id === "editor.LogicBinding")
      .map((c: any) => c.values ?? {});
  }, entityId);
}

/** Non-binding components of the entity (other-fields-untouched probe). */
async function snapshotOtherComponents(
  page: Page,
  entityId: string,
): Promise<Array<Record<string, unknown>>> {
  return page.evaluate((id: string) => {
    const raw = (window as any).__editorTest__.get_scene_snapshot();
    const snap = typeof raw === "string" ? JSON.parse(raw) : raw;
    const entity = (snap?.entities ?? []).find((e: any) => e.id === id);
    return (entity?.components ?? [])
      .filter((c: any) => c.type_id !== "editor.LogicBinding")
      .map((c: any) => ({ type_id: c.type_id, values: c.values ?? {} }));
  }, entityId);
}

async function logSize(page: Page): Promise<number> {
  return page.evaluate(() => {
    const raw = (window as any).__editorTest__.get_log_state();
    return JSON.parse(typeof raw === "string" ? raw : JSON.stringify(raw))
      .size as number;
  });
}

async function selectEntity(page: Page, id: string): Promise<void> {
  await page.locator(`[data-testid="hierarchy-entity-${id}"]`).click();
}

async function pickRecipe(page: Page, recipeId: string): Promise<void> {
  await page.locator('[data-testid="lb-add-btn"]').click();
  await page
    .locator('[data-testid="recipe-picker"]')
    .waitFor({ state: "visible", timeout: 30_000 });
  await page
    .locator(`[data-testid="recipe-btn-${recipeId}"]`)
    .click({ timeout: 30_000 });
}

/** Record every top-level dispatch_command type until restored. */
async function startRecordingDispatches(page: Page): Promise<void> {
  await page.evaluate(() => {
    const t = (window as any).__editorTest__;
    (t as any).__t485Orig = t.dispatch_command;
    (t as any).__t485Calls = [];
    t.dispatch_command = (json: string) => {
      let type = "?";
      try {
        type = JSON.parse(json)?.command?.type ?? "?";
      } catch {
        type = "?";
      }
      (t as any).__t485Calls.push(type);
      return (t as any).__t485Orig(json);
    };
  });
}

async function recordedDispatches(page: Page): Promise<string[]> {
  return page.evaluate(() => (window as any).__editorTest__.__t485Calls);
}

async function stopRecordingDispatches(page: Page): Promise<void> {
  await page.evaluate(() => {
    const t = (window as any).__editorTest__;
    t.dispatch_command = (t as any).__t485Orig;
  });
}

/** Real bridge undo/redo (TASK-484 witness pattern: trap = failure with cause). */
async function bridgeUndoRedo(
  page: Page,
  op: "undo" | "redo",
): Promise<void> {
  const res = await page.evaluate((operation) => {
    try {
      (window as any).__editorTest__[operation]();
      return { ok: true as boolean, error: "" };
    } catch (err) {
      return {
        ok: false,
        error: `${(err as Error)?.name ?? "Error"}: ${(err as Error)?.message ?? String(err)}`,
      };
    }
  }, op);
  expect(res.ok, `${op} trapped: ${res.error}`).toBe(true);
}

function fixtureScene(bindingValues: Record<string, unknown> | null): unknown {
  const components: Array<Record<string, unknown>> = [
    { type_id: "editor.Name", values: { name: "LinkTarget" } },
    {
      type_id: "editor.Transform2D",
      values: {
        translation: { x: 0, y: 0 },
        rotation: 0,
        scale: { x: 1, y: 1 },
      },
    },
    {
      type_id: "editor.Sprite2D",
      values: {
        asset: "t485.png",
        color: { r: 1, g: 1, b: 1, a: 1 },
        anchor: "Center",
      },
    },
  ];
  if (bindingValues !== null) {
    components.push({ type_id: "editor.LogicBinding", values: bindingValues });
  }
  return {
    version: "0.1",
    scene_id: "t485-scene",
    name: "t485-scene",
    entities: [{ id: ENTITY_ID, name: "LinkTarget", components }],
  };
}

async function loadFixture(
  page: Page,
  bindingValues: Record<string, unknown> | null,
): Promise<void> {
  await page.evaluate(
    (scene) => (window as any).__editorTest__.load_scene_json(JSON.stringify(scene)),
    fixtureScene(bindingValues),
  );
  await expect(
    page.locator(`[data-testid="hierarchy-entity-${ENTITY_ID}"]`),
  ).toBeVisible({ timeout: 15_000 });
}

test.describe("TASK-485 logic link change as one domain operation", () => {
  test("both-fields change, undo/redo, incomplete recreate, absent add, honest failure", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await boot(page);

    await page.evaluate(
      async ({ b64 }: { b64: string }) => {
        const bytes = Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
        await (window as any).__editorTest__.import_asset_file(
          "t485.png",
          "image/png",
          bytes,
        );
      },
      { b64: PNG_1X1_B64 },
    );
    const catalogued = await page.evaluate(
      async ({ ids }: { ids: string[] }) => {
        const t = (window as any).__editorTest__;
        for (const id of ids) {
          t.create_logic_graph_asset(id, `logic/${id}`);
        }
        for (let i = 0; i < 100; i++) {
          const entries = JSON.parse(t.list_logic_graph_assets());
          if (ids.every((id) => entries.some((e: any) => e.asset_id === id))) {
            return true;
          }
          await new Promise((r) => setTimeout(r, 100));
        }
        return false;
      },
      { ids: [PREV_GRAPH, NEXT_GRAPH] },
    );
    expect(catalogued, "both graphs entered the picker catalog").toBe(true);

    // ── Phase 1+2: both fields together, ONE dispatch/history
    // entry; real Undo restores both, Redo reapplies ───────────
    await loadFixture(page, { asset_id: PREV_GRAPH, version: 3 });
    expect(await snapshotBindings(page, ENTITY_ID)).toEqual([
      { asset_id: PREV_GRAPH, version: 3 },
    ]);
    const othersBefore = await snapshotOtherComponents(page, ENTITY_ID);
    await selectEntity(page, ENTITY_ID);
    await expect(page.locator('[data-testid="lb-entry-direct"]')).toBeVisible({
      timeout: 15_000,
    });

    const logBefore1 = await logSize(page);
    await startRecordingDispatches(page);
    await pickRecipe(page, NEXT_GRAPH);
    await expect
      .poll(async () => snapshotBindings(page, ENTITY_ID), {
        timeout: 15_000,
        message: "both binding values changed together",
      })
      .toEqual([{ asset_id: NEXT_GRAPH, version: 1 }]);
    const calls1 = await recordedDispatches(page);
    await stopRecordingDispatches(page);
    expect(
      calls1,
      `top-level dispatches for one pick: ${calls1.join(",")}`,
    ).toEqual(["Batch"]);
    expect(
      (await logSize(page)) - logBefore1,
      "one pick pushed exactly one operation-log entry",
    ).toBe(1);
    expect(
      await snapshotOtherComponents(page, ENTITY_ID),
      "no other component/field changed",
    ).toEqual(othersBefore);
    await expect(page.locator('[data-testid="toast-error"]')).toHaveCount(0);
    log485("both-fields-single-operation-verified", {
      bindings: await snapshotBindings(page, ENTITY_ID),
      calls: calls1,
    });

    await bridgeUndoRedo(page, "undo");
    await expect
      .poll(async () => snapshotBindings(page, ENTITY_ID), {
        timeout: 15_000,
        message: "undo restored both previous values",
      })
      .toEqual([{ asset_id: PREV_GRAPH, version: 3 }]);
    log485("undo-restores-both-values-verified", {
      bindings: await snapshotBindings(page, ENTITY_ID),
    });
    await bridgeUndoRedo(page, "redo");
    await expect
      .poll(async () => snapshotBindings(page, ENTITY_ID), {
        timeout: 15_000,
        message: "redo reapplied both values",
      })
      .toEqual([{ asset_id: NEXT_GRAPH, version: 1 }]);
    log485("redo-reapplies-both-values-verified", {
      bindings: await snapshotBindings(page, ENTITY_ID),
    });

    // ── Phase 3: incomplete component recreated in ONE Batch ───
    await loadFixture(page, { custom: true });
    expect(await snapshotBindings(page, ENTITY_ID)).toEqual([{ custom: true }]);
    await selectEntity(page, ENTITY_ID);
    await expect(page.locator('[data-testid="lb-entry-direct"]')).toBeVisible({
      timeout: 15_000,
    });
    const logBefore3 = await logSize(page);
    await startRecordingDispatches(page);
    await pickRecipe(page, NEXT_GRAPH);
    await expect
      .poll(async () => snapshotBindings(page, ENTITY_ID), {
        timeout: 15_000,
        message: "incomplete component recreated with binding",
      })
      .toEqual([{ custom: true, asset_id: NEXT_GRAPH, version: 1 }]);
    const calls3 = await recordedDispatches(page);
    await stopRecordingDispatches(page);
    expect(calls3, `top-level dispatches: ${calls3.join(",")}`).toEqual([
      "Batch",
    ]);
    expect(
      (await logSize(page)) - logBefore3,
      "recreate pushed exactly one operation-log entry",
    ).toBe(1);
    log485("incomplete-recreate-verified", {
      bindings: await snapshotBindings(page, ENTITY_ID),
      calls: calls3,
    });

    await bridgeUndoRedo(page, "undo");
    await expect
      .poll(async () => snapshotBindings(page, ENTITY_ID), {
        timeout: 15_000,
        message: "undo returned to the recreated component's predecessor",
      })
      .toHaveLength(1);
    const afterUndo3 = await snapshotBindings(page, ENTITY_ID);
    expect(afterUndo3[0].custom, "undo preserved the unrelated key").toBe(true);
    expect(
      afterUndo3[0].asset_id === undefined || afterUndo3[0].asset_id === "",
      "undo cleared the bound asset (absent or schema default)",
    ).toBe(true);
    await bridgeUndoRedo(page, "redo");
    await expect
      .poll(async () => snapshotBindings(page, ENTITY_ID), {
        timeout: 15_000,
        message: "redo recreated the bound component",
      })
      .toEqual([{ custom: true, asset_id: NEXT_GRAPH, version: 1 }]);
    log485("incomplete-undo-redo-verified", { bindings: afterUndo3 });

    // ── Phase 4: no component at all ───────────────────────────
    await loadFixture(page, null);
    expect(await snapshotBindings(page, ENTITY_ID)).toEqual([]);
    await selectEntity(page, ENTITY_ID);
    await expect(page.locator('[data-testid="lb-empty"]')).toContainText(
      "No logic binding on this entity",
      { timeout: 15_000 },
    );
    const logBefore4 = await logSize(page);
    await pickRecipe(page, NEXT_GRAPH);
    await expect
      .poll(async () => snapshotBindings(page, ENTITY_ID), {
        timeout: 15_000,
        message: "binding added from empty",
      })
      .toEqual([{ asset_id: NEXT_GRAPH, version: 1 }]);
    expect(
      (await logSize(page)) - logBefore4,
      "add-from-empty pushed exactly one operation-log entry",
    ).toBe(1);
    log485("add-from-empty-verified", {
      bindings: await snapshotBindings(page, ENTITY_ID),
    });

    // ── Phase 5: injected Batch failure — honest, no
    // compensation dispatches, document/history intact ─────────
    await loadFixture(page, { asset_id: PREV_GRAPH, version: 3 });
    await selectEntity(page, ENTITY_ID);
    await expect(page.locator('[data-testid="lb-entry-direct"]')).toBeVisible({
      timeout: 15_000,
    });
    const logBefore5 = await logSize(page);
    await page.evaluate(() => {
      const t = (window as any).__editorTest__;
      (t as any).__t485Orig = t.dispatch_command;
      (t as any).__t485Calls = [];
      t.dispatch_command = (json: string) => {
        let type = "?";
        try {
          type = JSON.parse(json)?.command?.type ?? "?";
        } catch {
          type = "?";
        }
        (t as any).__t485Calls.push(type);
        if (type === "Batch" && String(json).includes("editor.LogicBinding")) {
          throw new Error("kernel error: injected TASK-485 batch failure");
        }
        return (t as any).__t485Orig(json);
      };
    });
    try {
      await pickRecipe(page, NEXT_GRAPH);
      await expect(
        page
          .locator('[data-testid="toast-error"]')
          .filter({ hasText: "Add logic binding failed" }),
      ).toBeVisible({ timeout: 30_000 });
      await expect(
        page
          .locator('[data-testid="toast-error"]')
          .filter({ hasText: "injected TASK-485 batch failure" }),
      ).toBeVisible({ timeout: 30_000 });
      const calls5: string[] = await page.evaluate(
        () => (window as any).__editorTest__.__t485Calls,
      );
      expect(
        calls5,
        `dispatch attempts during failed pick: ${calls5.join(",")}`,
      ).toEqual(["Batch"]);
      expect(await snapshotBindings(page, ENTITY_ID)).toEqual([
        { asset_id: PREV_GRAPH, version: 3 },
      ]);
      expect(await logSize(page), "history untouched by the failure").toBe(
        logBefore5,
      );
      await expect(
        page.locator('[data-testid="lb-recipe-name-direct"]'),
      ).toContainText(PREV_GRAPH);
      log485("batch-failure-preserves-document-and-history", { calls: calls5 });
    } finally {
      await page.evaluate(() => {
        const t = (window as any).__editorTest__;
        t.dispatch_command = (t as any).__t485Orig;
      });
    }

    // Seam restored: the same pick now succeeds as one operation.
    await pickRecipe(page, NEXT_GRAPH);
    await expect
      .poll(async () => snapshotBindings(page, ENTITY_ID), {
        timeout: 15_000,
        message: "pick succeeds after seam restoration",
      })
      .toEqual([{ asset_id: NEXT_GRAPH, version: 1 }]);
    log485("recovery-after-failure-verified", {
      bindings: await snapshotBindings(page, ENTITY_ID),
    });

    expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);
  });
});
