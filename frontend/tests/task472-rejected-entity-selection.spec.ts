import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * TASK-472 — rejecting an entity create/delete keeps the selection.
 *
 * AC1: a rejected create, single delete or batch delete leaves the
 *   selection intact and produces exactly one error toast.
 * AC2: no-error-but-no-effect replies are also rejections (the
 *   returned document is verified): no selection move and no focus
 *   request for a rejected creation.
 * AC3: on success the creation selects + focuses the new row,
 *   deletions clear the selection, and Undo/Redo work from both
 *   keyboard and the Edit menu — for single operations and batches.
 *
 * Rejection is injected through the TASK-329 seam (patching the
 * exact `__editorTest__.dispatch_command` registry binding the
 * gateway calls, TASK-442 precedent): throwing the core's real
 * failure shape, or returning an unchanged snapshot without
 * applying the command.
 *
 * Config: playwright.task472.config.ts (own port 53172).
 */

const WASM_LOAD_TIMEOUT = 120_000;
const A = "t472-a";
const B = "t472-b";
const C = "t472-c";
const SEED_IDS = [A, B, C];

function log472(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK472[${name}] ` + JSON.stringify(data));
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
        scene_id: "task472-rejected-selection",
        name: "Task472 Rejected Selection",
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

// ── TASK-329 seam: patch the registry binding the gateway calls ──────

async function installThrowingDispatch(page: Page, message: string): Promise<void> {
  await page.evaluate((msg) => {
    const t = (window as any).__editorTest__;
    (t as any).__task472OrigDispatch = t.dispatch_command;
    t.dispatch_command = () => {
      throw new Error(msg);
    };
  }, message);
}

/** No-error reply whose snapshot is the UNCHANGED document: the
 * command pretends success but nothing was applied (AC2). */
async function installNoEffectDispatch(page: Page): Promise<void> {
  await page.evaluate(() => {
    const t = (window as any).__editorTest__;
    (t as any).__task472OrigDispatch = t.dispatch_command;
    t.dispatch_command = () => {
      const raw = t.get_scene_snapshot();
      const doc = typeof raw === "string" ? JSON.parse(raw) : raw;
      return JSON.stringify({ inverse: null, snapshot: doc });
    };
  });
}

async function uninstallDispatch(page: Page): Promise<void> {
  await page.evaluate(() => {
    const t = (window as any).__editorTest__;
    if ((t as any).__task472OrigDispatch) {
      t.dispatch_command = (t as any).__task472OrigDispatch;
      delete (t as any).__task472OrigDispatch;
    }
  });
}

async function expectSingleErrorToast(page: Page, text: string): Promise<void> {
  const toast = page.locator('[data-testid="toast-error"]');
  await expect(toast).toBeVisible({ timeout: 15_000 });
  await expect(toast).toContainText(text);
  await expect(toast).toHaveCount(1);
}

// ── Edit-menu sync helpers (TASK-363 precedent) ───────────────────────

async function openEditMenu(page: Page): Promise<void> {
  const trigger = page.locator('[data-testid="menu-edit"] .menu-trigger');
  const menu = page.locator(
    '[data-testid="menu-dropdown"][aria-label="Edit menu"]',
  );
  await expect
    .poll(
      async () => {
        if (await menu.isVisible()) return true;
        await trigger.click({ timeout: 5_000 }).catch(() => undefined);
        return menu.isVisible();
      },
      { timeout: 30_000 },
    )
    .toBe(true);
}

/** Wait until the menu item is enabled, then close the menu without
 * Escape (Escape clears the selection) so keyboard shortcuts run
 * with a plain button focused. */
async function syncMenuItemEnabledAndClose(
  page: Page,
  name: RegExp,
): Promise<void> {
  await openEditMenu(page);
  await expect(page.getByRole("menuitem", { name })).toBeEnabled({
    timeout: 30_000,
  });
  await page.locator('[data-testid="menu-edit"] .menu-trigger').click();
  await page.mouse.move(10, 10);
  await expect(
    page.locator('[data-testid="menu-dropdown"][aria-label="Edit menu"]'),
  ).toBeHidden({ timeout: 5_000 });
}

async function runMenuItem(page: Page, name: RegExp): Promise<void> {
  await openEditMenu(page);
  const item = page.getByRole("menuitem", { name });
  await expect(item).toBeEnabled({ timeout: 30_000 });
  await item.click();
}

async function selectRow(page: Page, id: string): Promise<void> {
  const row = page.locator(`[data-testid="hierarchy-entity-${id}"]`);
  await row.click({ timeout: 30_000 });
  await expect(row).toHaveAttribute("aria-selected", "true", {
    timeout: 10_000,
  });
}

test.describe("TASK-472 rejected entity mutations keep the selection", () => {
  test.beforeEach(async ({ page }) => {
    await boot(page);
    await seed(page);
  });

  test("AC1+AC2: rejected creation keeps selection and focus, one toast", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await selectRow(page, A);
    await expect
      .poll(() => activeTestId(page), { timeout: 10_000 })
      .toBe(`hierarchy-entity-${A}`);

    await installThrowingDispatch(
      page,
      "kernel error: injected TASK-472 create failure",
    );
    try {
      await page.locator('[data-testid="add-entity-btn"]').click();
      await expectSingleErrorToast(
        page,
        "Create entity failed: kernel error: injected TASK-472 create failure",
      );
    } finally {
      await uninstallDispatch(page);
    }

    // Selection intact; focus was never requested for the rejected
    // alta: it stays on the click source (the add button), no row
    // for a generated id is mounted or focused, document unchanged.
    expect(await selectedIds(page)).toEqual([A]);
    expect(await activeTestId(page)).toBe("add-entity-btn");
    await expect(
      page.locator('[data-testid^="hierarchy-entity-ent_"]'),
    ).toHaveCount(0);
    expect(await docIds(page)).toEqual([...SEED_IDS].sort());
    log472("create-rejected", { selected: await selectedIds(page) });
    expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);
  });

  test("AC1: rejected single delete keeps the selection, one toast", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await selectRow(page, A);

    await installThrowingDispatch(
      page,
      "kernel error: injected TASK-472 delete failure",
    );
    try {
      await page.keyboard.press("Delete");
      await expectSingleErrorToast(
        page,
        "Delete entity failed: kernel error: injected TASK-472 delete failure",
      );
    } finally {
      await uninstallDispatch(page);
    }

    expect(await selectedIds(page)).toEqual([A]);
    await expect(
      page.locator(`[data-testid="hierarchy-entity-${A}"]`),
    ).toBeVisible();
    expect(await docIds(page)).toEqual([...SEED_IDS].sort());
    log472("delete-rejected", { selected: await selectedIds(page) });
    expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);
  });

  test("AC1: rejected batch delete keeps the whole selection, one toast", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await selectRow(page, A);
    await page
      .locator(`[data-testid="hierarchy-entity-${B}"]`)
      .click({ modifiers: ["Control"] });
    await page
      .locator(`[data-testid="hierarchy-entity-${C}"]`)
      .click({ modifiers: ["Control"] });
    await expect
      .poll(() => selectedIds(page), { timeout: 10_000 })
      .toEqual([...SEED_IDS].sort());

    await installThrowingDispatch(
      page,
      "kernel error: injected TASK-472 batch delete failure",
    );
    try {
      await page.keyboard.press("Delete");
      await expectSingleErrorToast(
        page,
        "Delete entities failed: kernel error: injected TASK-472 batch delete failure",
      );
    } finally {
      await uninstallDispatch(page);
    }

    expect(await selectedIds(page)).toEqual([...SEED_IDS].sort());
    expect(await docIds(page)).toEqual([...SEED_IDS].sort());
    log472("batch-delete-rejected", { selected: await selectedIds(page) });
    expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);
  });

  test("AC2: no-error no-effect replies are rejections (create and delete)", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await selectRow(page, A);
    await expect
      .poll(() => activeTestId(page), { timeout: 10_000 })
      .toBe(`hierarchy-entity-${A}`);

    // Create pretends success but the entity never lands.
    await installNoEffectDispatch(page);
    try {
      await page.locator('[data-testid="add-entity-btn"]').click();
      const toast = page.locator('[data-testid="toast-error"]');
      await expect(toast).toBeVisible({ timeout: 15_000 });
      await expect(toast).toContainText("Create entity failed:");
      await expect(toast).toContainText(
        "is not present in the returned document",
      );
      await expect(toast).toHaveCount(1);
    } finally {
      await uninstallDispatch(page);
    }
    expect(await selectedIds(page)).toEqual([A]);
    expect(await activeTestId(page)).toBe("add-entity-btn");
    await expect(
      page.locator('[data-testid^="hierarchy-entity-ent_"]'),
    ).toHaveCount(0);
    expect(await docIds(page)).toEqual([...SEED_IDS].sort());
    // Clear the phase-1 toast so the phase-2 single-toast count
    // measures only the delete rejection.
    if ((await page.locator('[data-testid="toast-error"]').count()) > 0) {
      await page.locator('[data-testid="toast-dismiss"]').first().click();
    }
    await expect
      .poll(async () =>
        page.locator('[data-testid="toast-error"]').count(),
      )
      .toBe(0);

    // Delete pretends success but the entity survives.
    await installNoEffectDispatch(page);
    try {
      await page.keyboard.press("Delete");
      const toast = page.locator('[data-testid="toast-error"]');
      await expect(toast).toBeVisible({ timeout: 15_000 });
      await expect(toast).toContainText(
        `Delete entity failed: entities "${A}" still present in the returned document`,
      );
      await expect(toast).toHaveCount(1);
    } finally {
      await uninstallDispatch(page);
    }
    expect(await selectedIds(page)).toEqual([A]);
    expect(await docIds(page)).toEqual([...SEED_IDS].sort());
    log472("no-effect-rejected", { selected: await selectedIds(page) });
    expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);
  });

  test("AC3: successful creation selects and focuses; Undo/Redo by keyboard and Edit menu", async ({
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
    const createdRow = page.locator(
      `[data-testid="hierarchy-entity-${createdId}"]`,
    );
    await expect(createdRow).toHaveAttribute("aria-selected", "true", {
      timeout: 10_000,
    });
    await expect(createdRow).toBeFocused({ timeout: 10_000 });
    await expect(page.locator('[data-testid="toast-error"]')).toHaveCount(0);
    log472("create-ok", { createdId });

    // Keyboard undo removes the creation; selection clears to the
    // intentional empty state (TASK-363 semantics).
    await syncMenuItemEnabledAndClose(page, /^Undo/);
    await page.keyboard.press("Control+z");
    await expect(createdRow).toHaveCount(0, { timeout: 15_000 });
    await expect(page.getByText("No entity selected")).toBeVisible({
      timeout: 10_000,
    });
    expect(await docIds(page)).toEqual([...SEED_IDS].sort());

    // Edit-menu redo brings it back.
    await runMenuItem(page, /^Redo/);
    await expect(createdRow).toBeVisible({ timeout: 15_000 });
    expect(await docIds(page)).toHaveLength(4);

    // Edit-menu undo removes it again; keyboard redo restores it.
    await runMenuItem(page, /^Undo/);
    await expect(createdRow).toHaveCount(0, { timeout: 15_000 });
    await syncMenuItemEnabledAndClose(page, /^Redo/);
    await page.keyboard.press("Control+y");
    await expect(createdRow).toBeVisible({ timeout: 15_000 });
    expect(await docIds(page)).toHaveLength(4);
    log472("create-undo-redo-ok", { createdId });
    expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);
  });

  test("AC3: successful single and batch deletes clear selection; undo/redo by keyboard and menu", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    // Single delete (real Delete key).
    await selectRow(page, A);
    await page.keyboard.press("Delete");
    await expect
      .poll(() => docIds(page), { timeout: 30_000 })
      .toEqual([B, C].sort());
    await expect(page.getByText("No entity selected")).toBeVisible({
      timeout: 10_000,
    });
    await expect(page.locator('[data-testid="toast-error"]')).toHaveCount(0);

    // Menu undo restores it; keyboard redo removes it again.
    await runMenuItem(page, /^Undo/);
    await expect
      .poll(() => docIds(page), { timeout: 30_000 })
      .toEqual([...SEED_IDS].sort());
    await syncMenuItemEnabledAndClose(page, /^Redo/);
    await page.keyboard.press("Control+y");
    await expect
      .poll(() => docIds(page), { timeout: 30_000 })
      .toEqual([B, C].sort());
    log472("single-delete-ok", {});

    // Batch delete of the survivors (real Delete key, multi-select).
    await selectRow(page, B);
    await page
      .locator(`[data-testid="hierarchy-entity-${C}"]`)
      .click({ modifiers: ["Control"] });
    await expect
      .poll(() => selectedIds(page), { timeout: 10_000 })
      .toEqual([B, C].sort());
    await page.keyboard.press("Delete");
    await expect.poll(() => docIds(page), { timeout: 30_000 }).toEqual([]);
    await expect(page.getByText("No entity selected")).toBeVisible({
      timeout: 10_000,
    });
    await expect(page.locator('[data-testid="toast-error"]')).toHaveCount(0);

    // Keyboard undo restores the batch in one step; menu redo
    // removes it again.
    await syncMenuItemEnabledAndClose(page, /^Undo/);
    await page.keyboard.press("Control+z");
    await expect
      .poll(() => docIds(page), { timeout: 30_000 })
      .toEqual([B, C].sort());
    await runMenuItem(page, /^Redo/);
    await expect.poll(() => docIds(page), { timeout: 30_000 }).toEqual([]);
    log472("batch-delete-ok", {});
    expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);
  });
});
