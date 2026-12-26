import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * TASK-496 — a verified async completion preserves the selection
 * intent current at completion.
 *
 * AC1: select B while a create/delete of A is in flight → the
 *   completion lands in the document but does not rob focus or
 *   selection from B.
 * AC2: a multi-selection only loses ids that were really deleted;
 *   ids selected during the flight survive a batch delete.
 * AC3 (no interference): identical to TASK-472 — creation selects
 *   + focuses the new row, deletion clears the selection.
 *
 * The flight is held open through the TASK-329 seam (patching the
 * exact `__editorTest__.dispatch_command` registry binding the
 * gateway calls): CreateEntity/DeleteEntity/Batch-delete commands
 * park on a promise the test releases explicitly, after moving
 * the selection. The gateway awaits promise-returning bindings
 * (EditorGateway dispatchCommand), so this is the real handler
 * path, only timed.
 *
 * Config: playwright.task496.config.ts (own port 53196).
 */

const WASM_LOAD_TIMEOUT = 120_000;
const A = "t496-a";
const B = "t496-b";
const C = "t496-c";
const SEED_IDS = [A, B, C];

function log496(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK496[${name}] ` + JSON.stringify(data));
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
      typeof (window as any).__editorTest__.get_scene_snapshot === "function",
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
        scene_id: "task496-selection-intent",
        name: "Task496 Selection Intent",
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

// ── TASK-329 seam: park entity mutations on a deferred promise ───────

async function installDelayedDispatch(page: Page): Promise<void> {
  await page.evaluate(() => {
    const t = (window as any).__editorTest__;
    (t as any).__task496OrigDispatch = t.dispatch_command;
    (t as any).__task496Pending = [];
    t.dispatch_command = (json: string) => {
      const orig = (t as any).__task496OrigDispatch as (
        payload: string,
      ) => string;
      let type = "";
      let isDeleteBatch = false;
      try {
        const envelope = JSON.parse(json) as any;
        type = envelope?.command?.type ?? "";
        isDeleteBatch =
          type === "Batch" &&
          Array.isArray(envelope?.command?.commands) &&
          envelope.command.commands.some(
            (c: any) => c?.type === "DeleteEntity",
          );
      } catch {
        return orig(json);
      }
      if (type === "CreateEntity" || type === "DeleteEntity" || isDeleteBatch) {
        return new Promise<string>((resolve) => {
          (t as any).__task496Pending.push(() => resolve(orig(json)));
        });
      }
      return orig(json);
    };
  });
}

async function pendingCount(page: Page): Promise<number> {
  return page.evaluate(
    () =>
      ((window as any).__editorTest__.__task496Pending as unknown[] | undefined)
        ?.length ?? -1,
  );
}

async function expectParked(page: Page): Promise<void> {
  await expect
    .poll(() => pendingCount(page), { timeout: 15_000 })
    .toBe(1);
}

async function releasePending(page: Page): Promise<void> {
  await page.evaluate(() => {
    const pending = (window as any).__editorTest__.__task496Pending as Array<
      () => void
    >;
    pending.splice(0).forEach((release) => release());
  });
}

async function uninstallDispatch(page: Page): Promise<void> {
  await page.evaluate(() => {
    const t = (window as any).__editorTest__;
    if ((t as any).__task496OrigDispatch) {
      t.dispatch_command = (t as any).__task496OrigDispatch;
      delete (t as any).__task496OrigDispatch;
      delete (t as any).__task496Pending;
    }
  });
}

async function selectRow(page: Page, id: string): Promise<void> {
  const row = page.locator(`[data-testid="hierarchy-entity-${id}"]`);
  await row.click({ timeout: 30_000 });
  await expect(row).toHaveAttribute("aria-selected", "true", {
    timeout: 10_000,
  });
}

test.describe("TASK-496 async completion preserves selection intent", () => {
  test.beforeEach(async ({ page }) => {
    await boot(page);
    await seed(page);
  });

  test("AC1: create finishing after B was selected keeps B selected and focused", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await selectRow(page, A);
    await installDelayedDispatch(page);
    try {
      await page.locator('[data-testid="add-entity-btn"]').click();
      await expectParked(page);

      // The user moves the selection while creation is in flight.
      await selectRow(page, B);

      await releasePending(page);
      // The document effect lands…
      await expect
        .poll(async () => (await docIds(page)).length, { timeout: 30_000 })
        .toBe(4);
      const createdId = (await docIds(page)).find(
        (id) => !SEED_IDS.includes(id),
      );
      expect(createdId).toBeTruthy();
      // …but selection and keyboard focus stay with the user's B.
      expect(await selectedIds(page)).toEqual([B]);
      expect(await activeTestId(page)).toBe(`hierarchy-entity-${B}`);
      await expect(
        page.locator(`[data-testid="hierarchy-entity-${createdId}"]`),
      ).toHaveAttribute("aria-selected", "false");
      await expect(page.locator('[data-testid="toast-error"]')).toHaveCount(0);
      log496("create-race", { createdId, selected: await selectedIds(page) });
    } finally {
      await uninstallDispatch(page);
    }
    expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);
  });

  test("AC1: delete of A finishing after B was selected keeps B", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await selectRow(page, A);
    await installDelayedDispatch(page);
    try {
      await page.keyboard.press("Delete");
      await expectParked(page);

      await selectRow(page, B);

      await releasePending(page);
      await expect
        .poll(() => docIds(page), { timeout: 30_000 })
        .toEqual([B, C].sort());
      // A is gone from the document; B keeps selection and focus.
      expect(await selectedIds(page)).toEqual([B]);
      expect(await activeTestId(page)).toBe(`hierarchy-entity-${B}`);
      await expect(page.locator('[data-testid="toast-error"]')).toHaveCount(0);
      log496("delete-race", { selected: await selectedIds(page) });
    } finally {
      await uninstallDispatch(page);
    }
    expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);
  });

  test("AC2: batch delete finishing after C was selected keeps only C", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await selectRow(page, A);
    await page
      .locator(`[data-testid="hierarchy-entity-${B}"]`)
      .click({ modifiers: ["Control"] });
    await expect
      .poll(() => selectedIds(page), { timeout: 10_000 })
      .toEqual([A, B].sort());

    await installDelayedDispatch(page);
    try {
      await page.keyboard.press("Delete");
      await expectParked(page);

      // Plain click: the user's intent is now C alone.
      await selectRow(page, C);

      await releasePending(page);
      await expect
        .poll(() => docIds(page), { timeout: 30_000 })
        .toEqual([C]);
      expect(await selectedIds(page)).toEqual([C]);
      await expect(page.locator('[data-testid="toast-error"]')).toHaveCount(0);
      log496("batch-delete-race", { selected: await selectedIds(page) });
    } finally {
      await uninstallDispatch(page);
    }
    expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);
  });

  test("AC3: untouched create/delete keep the TASK-472 success behaviour", async ({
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
    const createdId = (await docIds(page)).find(
      (id) => !SEED_IDS.includes(id),
    );
    expect(createdId).toBeTruthy();
    const createdRow = page.locator(
      `[data-testid="hierarchy-entity-${createdId}"]`,
    );
    await expect(createdRow).toHaveAttribute("aria-selected", "true", {
      timeout: 10_000,
    });
    await expect(createdRow).toBeFocused({ timeout: 10_000 });
    await expect(page.locator('[data-testid="toast-error"]')).toHaveCount(0);
    log496("create-untouched", { createdId });

    // Untouched delete of the created entity clears the selection.
    await page.keyboard.press("Delete");
    await expect
      .poll(() => docIds(page), { timeout: 30_000 })
      .toEqual([...SEED_IDS].sort());
    await expect(page.getByText("No entity selected")).toBeVisible({
      timeout: 10_000,
    });
    await expect(page.locator('[data-testid="toast-error"]')).toHaveCount(0);
    log496("delete-untouched", {});
    expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);
  });
});
