import { test, expect, Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * TASK-45 — semantic command catalog.
 *
 * The same migrated action (`edit.delete`) must produce the same
 * result from every surface that projects its descriptor: keyboard
 * shortcut, Edit menu, command palette and hierarchy context menu.
 * Each deletion is then undone with Ctrl+Z (the `edit.undo`
 * descriptor) and must restore the entity equally.
 */

const WASM_LOAD_TIMEOUT = 120_000;

async function seedEntity(page: Page, id: string): Promise<void> {
  await page.evaluate(
    ([entityId]) =>
      (window as any).__editorTest__.load_scene_json(
        JSON.stringify({
          version: "0.1",
          scene_id: "task45-catalog",
          name: "Task45 Catalog",
          entities: [],
        }),
      ),
    [id],
  );
  await page.evaluate(
    ([entityId]) =>
      (window as any).__editorTest__.dispatch_command(
        JSON.stringify({
          command: {
            type: "CreateEntity",
            id: entityId,
            name: "CatalogVictim",
            components: [],
          },
          metadata: { authorship: "test", timestamp: 0 },
        }),
      ),
    [id],
  );
  await expect(
    page.locator(`[data-testid="hierarchy-entity-${id}"]`),
  ).toBeVisible({
    timeout: 10_000,
  });
}

async function entityCount(page: Page): Promise<number> {
  return page.evaluate(() => {
    const snap = (window as any).__editorTest__.get_scene_snapshot?.();
    const doc = typeof snap === "string" ? JSON.parse(snap) : snap;
    return doc?.entities?.length ?? -1;
  });
}

async function expectEntityGone(page: Page, id: string): Promise<void> {
  await expect(
    page.locator(`[data-testid="hierarchy-entity-${id}"]`),
  ).not.toBeVisible({
    timeout: 5_000,
  });
  await page.waitForFunction(
    (entityId) => {
      const snap = (window as any).__editorTest__.get_scene_snapshot?.();
      const doc = typeof snap === "string" ? JSON.parse(snap) : snap;
      return !(doc?.entities ?? []).some((e: any) => e.id === entityId);
    },
    id,
    { timeout: 5_000 },
  );
}

async function expectUndoRestores(page: Page, id: string): Promise<void> {
  await page.keyboard.press("Control+z");
  await expect(
    page.locator(`[data-testid="hierarchy-entity-${id}"]`),
  ).toBeVisible({
    timeout: 5_000,
  });
}

test.describe(
  "TASK-45 command catalog — edit.delete across surfaces",
  { tag: ["@domain"] },
  () => {
    test.beforeEach(async ({ page }) => {
      await page.goto("/?skip-welcome=1");
      await waitForEditorReady(page);
      await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
        timeout: WASM_LOAD_TIMEOUT,
      });
    });

    test("keyboard Delete removes the selected entity; Ctrl+Z restores it", async ({
      page,
    }) => {
      await seedEntity(page, "t45-key-e1");
      await page.locator('[data-testid="hierarchy-entity-t45-key-e1"]').click();
      await page.waitForTimeout(300);

      await page.keyboard.press("Delete");
      await expectEntityGone(page, "t45-key-e1");

      await expectUndoRestores(page, "t45-key-e1");
    });

    test("Edit menu Delete removes the selected entity; Ctrl+Z restores it", async ({
      page,
    }) => {
      await seedEntity(page, "t45-menu-e1");
      await page
        .locator('[data-testid="hierarchy-entity-t45-menu-e1"]')
        .click();
      await page.waitForTimeout(300);

      await page.click('[data-testid="menu-edit"] .menu-trigger');
      const item = page.getByTestId("menu-item-delete-entity");
      await expect(item).toBeVisible();
      await expect(item).toContainText("Delete Selection");
      await expect(item).toBeEnabled();
      await item.click();

      await expectEntityGone(page, "t45-menu-e1");

      await expectUndoRestores(page, "t45-menu-e1");
    });

    test("command palette Delete removes the selected entity; Ctrl+Z restores it", async ({
      page,
    }) => {
      await seedEntity(page, "t45-palette-e1");
      await page
        .locator('[data-testid="hierarchy-entity-t45-palette-e1"]')
        .click();
      await page.waitForTimeout(300);
      await page.evaluate(() => {
        const active = document.activeElement as HTMLElement | null;
        if (active && typeof active.blur === "function") active.blur();
      });

      await page.keyboard.press("Control+k");
      await expect(page.locator('[data-testid="command-palette"]')).toBeVisible(
        {
          timeout: 5_000,
        },
      );
      await page
        .locator('[data-testid="command-palette-input"]')
        .fill("delete");
      const paletteItem = page.locator(
        '[data-testid="command-palette-item-edit.delete"]',
      );
      await expect(paletteItem).toHaveCount(1, { timeout: 5_000 });
      await paletteItem.click();

      await expectEntityGone(page, "t45-palette-e1");

      await expectUndoRestores(page, "t45-palette-e1");
    });

    test("hierarchy context menu Delete removes the right-clicked entity; Ctrl+Z restores it", async ({
      page,
    }) => {
      await seedEntity(page, "t45-context-e1");
      // Deliberately do NOT select the row first: the context surface
      // passes its row as the descriptor target.
      await page
        .locator('[data-testid="hierarchy-entity-t45-context-e1"]')
        .click({
          button: "right",
        });

      const btn = page.getByTestId("hierarchy-context-delete-btn");
      await expect(btn).toBeVisible({ timeout: 5_000 });
      await expect(btn).toContainText("Delete Selection (Del)");
      await btn.click();

      await expectEntityGone(page, "t45-context-e1");

      await expectUndoRestores(page, "t45-context-e1");
    });

    test("menu Delete is disabled without a selection (shared availability)", async ({
      page,
    }) => {
      await seedEntity(page, "t45-avail-e1");
      expect(await entityCount(page)).toBe(1);
      // No row clicked: nothing selected.
      await page.click('[data-testid="menu-edit"] .menu-trigger');
      await expect(
        page.getByRole("menuitem", { name: "Delete" }),
      ).toBeDisabled();
    });
  },
);
