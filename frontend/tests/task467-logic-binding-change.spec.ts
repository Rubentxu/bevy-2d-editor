import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { dismissOnboardingIfVisible } from "./helpers/canonical-ui";

/**
 * TASK-467 — changing a direct entity's logic link is ONE confirmed
 * operation (R8-I).
 *
 * Characterization of the pre-fix flow: InspectorPanel's direct
 * onBind fired onRemoveComponent + onAddComponent (or two
 * onSetField) through `void` props without awaiting anything and
 * returned "direct" immediately, so LogicBindingSection reported
 * success before any dispatch landed. The scene handlers swallow
 * failures into toasts and never reject, and the kernel's
 * AddComponent PUSHES a new component instance (RemoveComponent
 * removes only the first match): a failed remove followed by the
 * blind add left TWO editor.LogicBinding components while the UI
 * showed success.
 *
 * Contract under test (TASK-485 supersedes the step protocol): the
 * change is ONE Batch dispatch through the domain handler,
 * confirmed by that operation's own result. A failed dispatch
 * leaves the previous binding exactly once and reports the error —
 * never success, never compensating dispatches from the view.
 *
 * Phases (all through the GUI, real WASM):
 *  1. Happy remove+add: entity with an empty editor.LogicBinding
 *     (no asset_id/version keys yet) binds via the picker; the
 *     snapshot then carries exactly ONE component
 *     {asset_id, version: 1 (integer)} and no error toast.
 *  2. Happy change as one operation: picking another graph updates
 *     asset_id in place (version already 1, so a single dispatch —
 *     the operation log grows by exactly one entry) with no
 *     duplication. TASK-484: real bridge undo restores the previous
 *     asset_id and redo reapplies the change (the historical
 *     `RuntimeError: unreachable` trap is gone on the current WASM).
 *  3. Injected Batch failure (TASK-329 dispatch seam, the same
 *     patch point as TASK-442): the bind attempt reports the
 *     injected cause AND the section failure after exactly ONE
 *     Batch dispatch, and the previous (empty) component remains
 *     the only one in the snapshot, still visible in the section.
 *  4. Unbind: with the fault still injected, Remove reports the
 *     failure and the binding stays; after restoring the seam, the
 *     same click removes it and the empty state returns.
 *
 * Config: playwright.task467.config.ts (own port 53167).
 */

const WASM_LOAD_TIMEOUT = 120_000;
const ENTITY_ID = "t467-a";
const PREV_GRAPH = "t467-prev";
const NEXT_GRAPH = "t467-next";
// 1x1 transparent PNG so the fixture Sprite2D asset exists.
const PNG_1X1_B64 =
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8Xw8AAwMCAO+ip1sAAAAASUVORK5CYII=";

function log467(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK467[${name}] ` + JSON.stringify(data));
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
        typeof t?.undo === "function" &&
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

/** Fixture: direct Sprite2D entity carrying an EMPTY LogicBinding. */
async function loadFixture(page: Page): Promise<void> {
  await page.evaluate(
    (scene) => (window as any).__editorTest__.load_scene_json(JSON.stringify(scene)),
    {
      version: "0.1",
      scene_id: "t467-scene",
      name: "t467-scene",
      entities: [
        {
          id: ENTITY_ID,
          name: "LinkTarget",
          components: [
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
                asset: "t467.png",
                color: { r: 1, g: 1, b: 1, a: 1 },
                anchor: "Center",
              },
            },
            // Empty values: no asset_id/version keys, so changing the
            // link must recreate the component (remove + add) — the
            // R8-I path. load_scene_json installs the document
            // verbatim (no schema-default materialization on load).
            { type_id: "editor.LogicBinding", values: {} },
          ],
        },
      ],
    },
  );
  await expect(
    page.locator(`[data-testid="hierarchy-entity-${ENTITY_ID}"]`),
  ).toBeVisible({ timeout: 15_000 });
}

test.describe("TASK-467 direct logic link change as one confirmed operation", () => {
  test("happy remove+add and change+undo; injected remove failure preserves previous binding and reports error", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await boot(page);

    // Sprite asset + two registrable graphs for the picker.
    await page.evaluate(
      async ({ b64 }: { b64: string }) => {
        const bytes = Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
        await (window as any).__editorTest__.import_asset_file(
          "t467.png",
          "image/png",
          bytes,
        );
      },
      { b64: PNG_1X1_B64 },
    );
    // The picker lists the graph CATALOG (list_logic_graph_assets);
    // register_logic_graph_wasm publishes only to the evaluation
    // registry and never appears there (observed in the first run:
    // picker showed builtins only). Create catalog entries instead
    // (task459 pattern) and poll until both are listed.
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
    log467("graphs-catalogued", { prev: PREV_GRAPH, next: NEXT_GRAPH });

    await loadFixture(page);
    // AC1 characterization: the empty component is present exactly
    // once, with no binding fields, and the section shows it as the
    // explicit unassigned entry (not the empty state).
    expect(await snapshotBindings(page, ENTITY_ID)).toEqual([{}]);
    await selectEntity(page, ENTITY_ID);
    await expect(page.locator('[data-testid="lb-entry-direct"]')).toBeVisible({
      timeout: 15_000,
    });
    await expect(
      page.locator('[data-testid="lb-recipe-name-direct"]'),
    ).toContainText("Unassigned graph");
    log467("fixture-empty-binding", { bindings: await snapshotBindings(page, ENTITY_ID) });

    // ── Phase 1: happy remove+add (empty component -> bound) ────
    await pickRecipe(page, NEXT_GRAPH);
    await expect
      .poll(async () => snapshotBindings(page, ENTITY_ID), {
        timeout: 15_000,
        message: "binding created with integer version 1",
      })
      .toEqual([{ asset_id: NEXT_GRAPH, version: 1 }]);
    const afterBind = await snapshotBindings(page, ENTITY_ID);
    expect(
      Number.isInteger(afterBind[0].version),
      "version persisted as integer 1",
    ).toBe(true);
    await expect(
      page.locator('[data-testid="lb-recipe-name-direct"]'),
    ).toContainText(NEXT_GRAPH, { timeout: 15_000 });
    await expect(page.locator('[data-testid="toast-error"]')).toHaveCount(0);
    log467("happy-remove-add-verified", { bindings: afterBind });

    // ── Phase 2: happy change (complete -> complete) as ONE op ──
    // Version is already 1, so the confirmed change is a single
    // Batch dispatch of one SetComponentField: the operation log
    // must grow by exactly ONE entry and the snapshot keeps
    // exactly one component.
    //
    // TASK-484: AC3's "one undo restores" half IS exercised below
    // with the real bridge undo()/redo() — the RuntimeError trap
    // recorded here during TASK-467 is gone on the current WASM
    // artifact (post TASK-456 lazy Instant).
    const logSizeBefore = await page.evaluate(() => {
      const raw = (window as any).__editorTest__.get_log_state();
      return JSON.parse(typeof raw === "string" ? raw : JSON.stringify(raw))
        .size as number;
    });
    await pickRecipe(page, PREV_GRAPH);
    await expect
      .poll(async () => snapshotBindings(page, ENTITY_ID), {
        timeout: 15_000,
        message: "binding asset updated in place",
      })
      .toEqual([{ asset_id: PREV_GRAPH, version: 1 }]);
    const logSizeAfter = await page.evaluate(() => {
      const raw = (window as any).__editorTest__.get_log_state();
      return JSON.parse(typeof raw === "string" ? raw : JSON.stringify(raw))
        .size as number;
    });
    expect(
      logSizeAfter - logSizeBefore,
      "confirmed change pushed exactly one operation-log entry",
    ).toBe(1);
    await expect(page.locator('[data-testid="toast-error"]')).toHaveCount(0);
    log467("happy-change-single-operation-verified", {
      bindings: await snapshotBindings(page, ENTITY_ID),
      logDelta: logSizeAfter - logSizeBefore,
    });

    // ── Phase 2b (TASK-484): real Undo restores, Redo reapplies ──
    // One bridge undo must return asset_id to NEXT_GRAPH (the
    // pre-change value from Phase 1); redo must reapply PREV_GRAPH.
    const bridgeUndoRedo = async (op: "undo" | "redo") => {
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
    };
    await bridgeUndoRedo("undo");
    await expect
      .poll(async () => snapshotBindings(page, ENTITY_ID), {
        timeout: 15_000,
        message: "undo restored previous binding",
      })
      .toEqual([{ asset_id: NEXT_GRAPH, version: 1 }]);
    log467("undo-restores-binding-verified", {
      bindings: await snapshotBindings(page, ENTITY_ID),
    });
    await bridgeUndoRedo("redo");
    await expect
      .poll(async () => snapshotBindings(page, ENTITY_ID), {
        timeout: 15_000,
        message: "redo reapplied binding change",
      })
      .toEqual([{ asset_id: PREV_GRAPH, version: 1 }]);
    log467("redo-reapplies-binding-verified", {
      bindings: await snapshotBindings(page, ENTITY_ID),
    });

    // ── Phase 3+4: injected dispatch failure ─────────────────────
    // Back to the empty-component fixture (the remove+add path),
    // then patch the exact dispatch binding the gateway calls
    // (TASK-329 seam, TASK-442 precedent) to fail the single Batch
    // carrying editor.LogicBinding (bind) and the top-level
    // editor.LogicBinding removal (unbind), recording every
    // command type. TASK-485: the view no longer issues separate
    // remove/add steps, so the failure lands on the one Batch.
    await loadFixture(page);
    expect(await snapshotBindings(page, ENTITY_ID)).toEqual([{}]);
    await selectEntity(page, ENTITY_ID);
    await expect(page.locator('[data-testid="lb-entry-direct"]')).toBeVisible({
      timeout: 15_000,
    });
    await page.evaluate(() => {
      const t = (window as any).__editorTest__;
      (t as any).__t467Orig = t.dispatch_command;
      (t as any).__t467Calls = [];
      t.dispatch_command = (json: string) => {
        let type = "?";
        try {
          type = JSON.parse(json)?.command?.type ?? "?";
        } catch {
          type = "?";
        }
        (t as any).__t467Calls.push(type);
        if (
          (type === "Batch" || type === "RemoveComponent") &&
          String(json).includes("editor.LogicBinding")
        ) {
          throw new Error("kernel error: injected TASK-467 batch failure");
        }
        return (t as any).__t467Orig(json);
      };
    });
    try {
      await pickRecipe(page, NEXT_GRAPH);
      // The failure is reported (handler cause + section failure),
      // never presented as success.
      await expect(
        page
          .locator('[data-testid="toast-error"]')
          .filter({ hasText: "injected TASK-467 batch failure" }),
      ).toBeVisible({ timeout: 30_000 });
      await expect(
        page
          .locator('[data-testid="toast-error"]')
          .filter({ hasText: "Add logic binding failed" }),
      ).toBeVisible({ timeout: 30_000 });
      // One domain operation: exactly one Batch attempt, no
      // separate remove/add steps and no compensating dispatches
      // from the view...
      const calls: string[] = await page.evaluate(
        () => (window as any).__editorTest__.__t467Calls,
      );
      expect(calls, `dispatch calls: ${calls.join(",")}`).toEqual(["Batch"]);
      // ...and the previous binding remains the ONLY component,
      // still visible in the section (no duplicate, no loss).
      expect(await snapshotBindings(page, ENTITY_ID)).toEqual([{}]);
      await expect(page.locator('[data-testid="lb-entry-direct"]')).toBeVisible();
      await expect(
        page.locator('[data-testid="lb-recipe-name-direct"]'),
      ).toContainText("Unassigned graph");
      log467("remove-failure-preserves-previous", { calls });

      // Unbind under the same fault: reported, binding stays.
      await page.locator('[data-testid="lb-remove-btn-direct"]').click();
      await expect(
        page
          .locator('[data-testid="toast-error"]')
          .filter({ hasText: "Remove logic binding failed" }),
      ).toBeVisible({ timeout: 30_000 });
      expect(await snapshotBindings(page, ENTITY_ID)).toEqual([{}]);
      await expect(page.locator('[data-testid="lb-entry-direct"]')).toBeVisible();
      log467("unbind-failure-preserves-binding", {});
    } finally {
      await page.evaluate(() => {
        const t = (window as any).__editorTest__;
        t.dispatch_command = (t as any).__t467Orig;
      });
    }

    // Seam restored: the same remove now confirms and the section
    // returns to its explicit empty state.
    await page.locator('[data-testid="lb-remove-btn-direct"]').click();
    await expect
      .poll(async () => snapshotBindings(page, ENTITY_ID), {
        timeout: 15_000,
        message: "confirmed remove empties the binding",
      })
      .toEqual([]);
    await expect(page.locator('[data-testid="lb-empty"]')).toContainText(
      "No logic binding on this entity",
      { timeout: 15_000 },
    );
    log467("unbind-success-verified", {});

    expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);
  });
});
