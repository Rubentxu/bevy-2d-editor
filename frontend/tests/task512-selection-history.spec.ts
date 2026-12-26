import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * TASK-512 — the selection intent current at completion also wins
 * across Undo/Redo flights and across a context return
 * (A→B→A tab round-trip during the flight).
 *
 * AC1: a real document change (including returning to the same
 *   scene id) during a flight means no stale completion writes
 *   selection or focus.
 * AC2 (policy): selection intent is EVENT-based — selecting B and
 *   back to A during a flight still counts as moved (the last
 *   deliberate selection wins); focus-only (no selection change)
 *   does not move the intent.
 * AC3: Undo/Redo finishing after a newer compatible selection keep
 *   that selection; they never select a non-existent entity.
 *
 * Flights are held open through the TASK-329 seam (patching the
 * exact `__editorTest__` registry bindings the gateway calls:
 * `dispatch_command` for create, `undo`/`redo` for history).
 *
 * Config: playwright.task512.config.ts (own port 53112).
 */

const WASM_LOAD_TIMEOUT = 120_000;
const A = "t512-a";
const B = "t512-b";
const C = "t512-c";
const SEED_IDS = [A, B, C];

function log512(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK512[${name}] ` + JSON.stringify(data));
}

async function boot(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.waitForFunction(
    () =>
      typeof (window as any).__editorTest__.load_scene_json === "function" &&
      typeof (window as any).__editorTest__.dispatch_command === "function" &&
      typeof (window as any).__editorTest__.get_scene_snapshot === "function" &&
      typeof (window as any).__editorTest__.undo === "function" &&
      typeof (window as any).__editorTest__.redo === "function",
    undefined,
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.waitForTimeout(1000);
}

async function seed(page: Page): Promise<void> {
  await page.evaluate((ids) => {
    (window as any).__editorTest__.load_scene_json(
      JSON.stringify({
        version: "0.1",
        scene_id: "task512-selection-history",
        name: "Task512 Selection History",
        entities: ids.map((id) => ({
          id,
          name: `Hero ${id}`,
          components: [
            { type_id: "editor.Name", values: { name: `Hero ${id}` } },
          ],
        })),
      }),
    );
  }, SEED_IDS);
  for (const id of SEED_IDS) {
    await expect(
      page.locator(`[data-testid="hierarchy-entity-${id}"]`),
    ).toBeVisible({ timeout: 10_000 });
  }
}

/** Ids of rows currently exposed as selected (aria-selected=true). */
async function selectedIds(page: Page): Promise<string[]> {
  return page.evaluate(() =>
    Array.from(
      document.querySelectorAll<HTMLElement>(
        '[data-testid^="hierarchy-entity-"]',
      ),
    )
      .filter((el) => !el.getAttribute("data-testid")!.includes("-input-"))
      .filter((el) => el.getAttribute("aria-selected") === "true")
      .map((el) => el.getAttribute("data-testid")!.replace("hierarchy-entity-", ""))
      .sort(),
  );
}

async function docIds(page: Page): Promise<string[]> {
  return page.evaluate(() => {
    const raw = (window as any).__editorTest__.get_scene_snapshot?.();
    const doc = typeof raw === "string" ? JSON.parse(raw) : raw;
    return (doc?.entities ?? []).map((e: any) => e.id).sort();
  });
}

async function activeTestId(page: Page): Promise<string | null> {
  return page.evaluate(
    () => document.activeElement?.getAttribute("data-testid") ?? null,
  );
}

async function selectRow(page: Page, id: string): Promise<void> {
  const row = page.locator(`[data-testid="hierarchy-entity-${id}"]`);
  await row.click({ timeout: 30_000 });
  await expect(row).toHaveAttribute("aria-selected", "true", {
    timeout: 10_000,
  });
}

// ── TASK-329 seam: park create / undo / redo on deferred promises ────

async function installDelayedOps(page: Page): Promise<void> {
  await page.evaluate(() => {
    const t = (window as any).__editorTest__;
    (t as any).__task512OrigDispatch = t.dispatch_command;
    (t as any).__task512OrigUndo = t.undo;
    (t as any).__task512OrigRedo = t.redo;
    (t as any).__task512Pending = [];
    const park = (orig: (...a: any[]) => any) => (...args: any[]) =>
      new Promise<string>((resolve) => {
        (t as any).__task512Pending.push(() => resolve(orig(...args)));
      });
    t.dispatch_command = (json: string) => {
      const orig = (t as any).__task512OrigDispatch as (
        payload: string,
      ) => string;
      let type = "";
      try {
        type = (JSON.parse(json) as any)?.command?.type ?? "";
      } catch {
        return orig(json);
      }
      return type === "CreateEntity" ? park(orig)(json) : orig(json);
    };
    t.undo = park((t as any).__task512OrigUndo);
    t.redo = park((t as any).__task512OrigRedo);
  });
}

async function pendingCount(page: Page): Promise<number> {
  return page.evaluate(
    () =>
      ((window as any).__editorTest__.__task512Pending as unknown[] | undefined)
        ?.length ?? -1,
  );
}

async function expectParked(page: Page): Promise<void> {
  await expect.poll(() => pendingCount(page), { timeout: 15_000 }).toBe(1);
}

async function releasePending(page: Page): Promise<void> {
  await page.evaluate(() => {
    const pending = (window as any).__editorTest__.__task512Pending as Array<
      () => void
    >;
    pending.splice(0).forEach((release) => release());
  });
}

async function uninstallOps(page: Page): Promise<void> {
  await page.evaluate(() => {
    const t = (window as any).__editorTest__;
    if ((t as any).__task512OrigDispatch) {
      t.dispatch_command = (t as any).__task512OrigDispatch;
      t.undo = (t as any).__task512OrigUndo;
      t.redo = (t as any).__task512OrigRedo;
      delete (t as any).__task512OrigDispatch;
      delete (t as any).__task512OrigUndo;
      delete (t as any).__task512OrigRedo;
      delete (t as any).__task512Pending;
    }
  });
}

test.describe("TASK-512 selection intent across history and context return", () => {
  test.beforeEach(async ({ page }) => {
    await boot(page);
    await seed(page);
  });

  test("AC3: undo finishing after B was selected keeps B (document still reverts)", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await selectRow(page, A);
    // Untouched create: the new entity takes the selection (TASK-472).
    await page.locator('[data-testid="add-entity-btn"]').click();
    await expect
      .poll(async () => (await docIds(page)).length, { timeout: 30_000 })
      .toBe(4);
    const createdId = (await docIds(page)).find((id) => !SEED_IDS.includes(id));
    expect(createdId).toBeTruthy();
    await expect(
      page.locator(`[data-testid="hierarchy-entity-${createdId}"]`),
    ).toHaveAttribute("aria-selected", "true", { timeout: 10_000 });

    await installDelayedOps(page);
    try {
      await page.keyboard.press("Control+z");
      await expectParked(page);

      // The user selects B while undo is in flight.
      await selectRow(page, B);

      await releasePending(page);
      await expect.poll(() => docIds(page), { timeout: 30_000 }).toEqual(
        [...SEED_IDS].sort(),
      );
      // The created entity is gone; B keeps selection and focus.
      expect(await selectedIds(page)).toEqual([B]);
      expect(await activeTestId(page)).toBe(`hierarchy-entity-${B}`);
      await expect(page.locator('[data-testid="toast-error"]')).toHaveCount(0);
      log512("undo-moved", { createdId, selected: await selectedIds(page) });
    } finally {
      await uninstallOps(page);
    }
    expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);
  });

  test("AC3: redo finishing after C was selected keeps C and never selects the restored entity", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await selectRow(page, A);
    await page.locator('[data-testid="add-entity-btn"]').click();
    await expect
      .poll(async () => (await docIds(page)).length, { timeout: 30_000 })
      .toBe(4);
    const createdId = (await docIds(page)).find((id) => !SEED_IDS.includes(id));
    expect(createdId).toBeTruthy();

    // Untouched undo of the creation: selection clears (TASK-363).
    await page.keyboard.press("Control+z");
    await expect.poll(() => docIds(page), { timeout: 30_000 }).toEqual(
      [...SEED_IDS].sort(),
    );

    await selectRow(page, B);
    await installDelayedOps(page);
    try {
      await page.keyboard.press("Control+y");
      await expectParked(page);

      // The user moves to C while redo is in flight.
      await selectRow(page, C);

      await releasePending(page);
      await expect
        .poll(async () => (await docIds(page)).length, { timeout: 30_000 })
        .toBe(4);
      // The entity is restored, but C — the live intent — keeps
      // selection and focus; the restored row is not selected.
      expect(await selectedIds(page)).toEqual([C]);
      expect(await activeTestId(page)).toBe(`hierarchy-entity-${C}`);
      await expect(
        page.locator(`[data-testid="hierarchy-entity-${createdId}"]`),
      ).toHaveAttribute("aria-selected", "false");
      await expect(page.locator('[data-testid="toast-error"]')).toHaveCount(0);
      log512("redo-moved", { createdId, selected: await selectedIds(page) });
    } finally {
      await uninstallOps(page);
    }
    expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);
  });

  test("AC2: create finishing after select B then back to A keeps A (event intent, not value)", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await selectRow(page, A);
    await installDelayedOps(page);
    try {
      await page.locator('[data-testid="add-entity-btn"]').click();
      await expectParked(page);

      // Deliberate moves during the flight: A -> B -> A. The final
      // value equals the dispatch-time value, but the intent MOVED.
      await selectRow(page, B);
      await selectRow(page, A);

      await releasePending(page);
      await expect
        .poll(async () => (await docIds(page)).length, { timeout: 30_000 })
        .toBe(4);
      const createdId = (await docIds(page)).find(
        (id) => !SEED_IDS.includes(id),
      );
      expect(createdId).toBeTruthy();
      expect(await selectedIds(page)).toEqual([A]);
      expect(await activeTestId(page)).toBe(`hierarchy-entity-${A}`);
      await expect(
        page.locator(`[data-testid="hierarchy-entity-${createdId}"]`),
      ).toHaveAttribute("aria-selected", "false");
      await expect(page.locator('[data-testid="toast-error"]')).toHaveCount(0);
      log512("create-aba", { createdId, selected: await selectedIds(page) });
    } finally {
      await uninstallOps(page);
    }
    expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);
  });

  test("AC1: create flight spanning a tab round-trip A->B->A writes no selection on return", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    // Setup (bridge only): register the seeded scene clean, create
    // scene B, and land back on A so the flight below is pure UI.
    const ids = await page.evaluate(async () => {
      const t = (window as any).__editorTest__;
      await t.save_scene("task512-a");
      const aId = (t.list_scenes_extended() as Array<any>).find(
        (s) => s.is_active,
      )?.id;
      const bId = await t.scene_create("task512-b");
      await t.scene_switch(aId);
      return { aId, bId };
    });
    expect(ids.aId).toBeTruthy();
    expect(ids.bId).toBeTruthy();
    await expect
      .poll(() => docIds(page), { timeout: 30_000 })
      .toEqual([...SEED_IDS].sort());

    await selectRow(page, A);
    await installDelayedOps(page);
    try {
      await page.locator('[data-testid="add-entity-btn"]').click();
      await expectParked(page);

      // Real tab round-trip while creation is parked: A -> B -> A.
      // A dirty guard may intercept a leg; Discard is the user's
      // real continuation (multi-scene pattern).
      const clickTabAndLand = async (id: string): Promise<void> => {
        await page.locator(`[data-testid="scene-tab-${id}"]`).click();
        const unsaved = page.locator('[data-testid="unsaved-dialog"]');
        await unsaved
          .waitFor({ state: "visible", timeout: 2_000 })
          .catch(() => {});
        if (await unsaved.isVisible().catch(() => false)) {
          await page.locator('[data-testid="unsaved-discard-btn"]').click();
        }
        await page.waitForFunction(
          (expected: string) =>
            (window as any).__editorTest__.get_current_scene_id() === expected,
          id,
          { timeout: 15_000 },
        );
      };
      await clickTabAndLand(ids.bId);
      await clickTabAndLand(ids.aId);

      // The user touches the selection in the returned-to scene.
      await selectRow(page, B);

      await releasePending(page);
      await expect
        .poll(async () => (await docIds(page)).length, { timeout: 30_000 })
        .toBe(4);
      const createdId = (await docIds(page)).find(
        (id) => !SEED_IDS.includes(id),
      );
      expect(createdId).toBeTruthy();
      expect(await selectedIds(page)).toEqual([B]);
      expect(await activeTestId(page)).toBe(`hierarchy-entity-${B}`);
      await expect(
        page.locator(`[data-testid="hierarchy-entity-${createdId}"]`),
      ).toHaveAttribute("aria-selected", "false");
      await expect(page.locator('[data-testid="toast-error"]')).toHaveCount(0);
      log512("create-roundtrip", {
        createdId,
        selected: await selectedIds(page),
      });
    } finally {
      await uninstallOps(page);
    }
    expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);
  });
});
