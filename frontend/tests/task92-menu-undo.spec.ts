import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task92-menu-undo (TASK-92) — Edit-menu Undo/Redo must revert and
 * re-apply the last change with the mouse alone, exactly like the
 * Ctrl+Z / Ctrl+Y shortcuts do.
 *
 * Real user flow only: the entity is seeded through the bridge (test
 * setup), then selected in the hierarchy and edited in the Inspector
 * translation.x field. Undo/Redo are driven by clicking the Edit menu
 * items; the bridge snapshot is used solely to cross-check the
 * observable document state.
 *
 * The walkthrough that raised TASK-92 edited the field, opened Edit
 * and clicked Undo: the document did not move (the undo was absorbed
 * by a redundant commit of the field value logged when focus left the
 * Inspector). Ctrl+Z afterwards reverted at once.
 *
 * Config: playwright.task92.config.ts (port 5277, 1280x800).
 */

const WASM_LOAD_TIMEOUT = 120_000;
const ENTITY_ID = "t92-hero";

async function boot(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.waitForFunction(
    () =>
      typeof (window as any).__editorTest__.load_scene_json === "function" &&
      typeof (window as any).__editorTest__.get_scene_snapshot === "function",
    undefined,
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.waitForTimeout(1000);
}

async function seedHero(page: Page): Promise<void> {
  await page.evaluate((entityId) => {
    (window as any).__editorTest__.load_scene_json(
      JSON.stringify({
        version: "0.1",
        scene_id: "task92-menu-undo",
        name: "Task92 Menu Undo",
        entities: [
          {
            id: entityId,
            name: "MenuUndoHero",
            components: [
              { type_id: "editor.Name", values: { name: "MenuUndoHero" } },
              {
                type_id: "editor.Transform2D",
                values: {
                  translation: { x: 10, y: 0 },
                  rotation: 0,
                  scale: { x: 1, y: 1 },
                },
              },
            ],
          },
        ],
      }),
    );
  }, ENTITY_ID);
  await expect(
    page.locator(`[data-testid="hierarchy-entity-${ENTITY_ID}"]`),
  ).toBeVisible({ timeout: 10_000 });
}

async function heroX(page: Page): Promise<number | null> {
  return page.evaluate((entityId) => {
    const raw = (window as any).__editorTest__.get_scene_snapshot?.();
    const doc = typeof raw === "string" ? JSON.parse(raw) : raw;
    const ent = (doc?.entities ?? []).find((e: any) => e.id === entityId);
    const comp = (ent?.components ?? []).find((c: any) =>
      /Transform2D/.test(c.type_id ?? ""),
    );
    return comp?.values?.translation?.x ?? null;
  }, ENTITY_ID);
}

async function expectHeroX(page: Page, expected: number): Promise<void> {
  await expect.poll(() => heroX(page), { timeout: 10_000 }).toBe(expected);
}

function editMenuItem(page: Page, name: RegExp) {
  return page.getByRole("menuitem", { name });
}

async function openEditMenu(page: Page): Promise<void> {
  // The trigger is a toggle and hovering it schedules an open after
  // 200ms (MenuDropdown.handleMouseEnter). On a slow runner the click
  // can land after that timer fired — toggling the menu closed so the
  // items never appear. Ensure-open instead: click only while the
  // menu is not visible, and poll until it is.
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

/** Edit a numeric Inspector field the way a user does: type, then Tab (blur commits). */
async function editTranslationX(page: Page, value: string): Promise<void> {
  await page.locator(`[data-testid="hierarchy-entity-${ENTITY_ID}"]`).click();
  const field = page.locator('[data-testid="field-translation-x"]');
  await expect(field).toBeVisible({ timeout: 10_000 });
  await field.fill(value);
  await page.keyboard.press("Tab");
}

test.describe("TASK-92 menu Undo/Redo", () => {
  test.beforeEach(async ({ page }) => {
    await boot(page);
  });

  test("menu Undo reverts a field edit, menu Redo reapplies it, shortcuts still work", async ({
    page,
  }) => {
    await seedHero(page);
    await expectHeroX(page, 10);

    // Honest availability with an empty log: both items disabled.
    await openEditMenu(page);
    await expect(editMenuItem(page, /^Undo/)).toBeDisabled();
    await expect(editMenuItem(page, /^Redo/)).toBeDisabled();
    await page.keyboard.press("Escape");

    // One real edit through the Inspector field.
    await editTranslationX(page, "555");
    await expectHeroX(page, 555);

    // With the edit logged: Undo enabled, Redo still disabled.
    await openEditMenu(page);
    await expect(editMenuItem(page, /^Undo/)).toBeEnabled();
    await expect(editMenuItem(page, /^Redo/)).toBeDisabled();

    // AC1: clicking Undo in the Edit menu (mouse only, no shortcut)
    // reverts the field edit in the observable document.
    await editMenuItem(page, /^Undo/).click();
    await expectHeroX(page, 10);

    // AC2: Redo is now offered and clicking it reapplies the edit
    // that the menu itself undid.
    await openEditMenu(page);
    await expect(editMenuItem(page, /^Redo/)).toBeEnabled();
    await editMenuItem(page, /^Redo/).click();
    await expectHeroX(page, 555);

    // AC3: the keyboard paths still drive the same history. The
    // shortcut handler gates on the React log state, which lags the
    // bridge snapshot by a poll cycle, so sync on the observable
    // menu availability before each press.
    await openEditMenu(page);
    await expect(editMenuItem(page, /^Undo/)).toBeEnabled();
    await page.keyboard.press("Escape");
    await page.keyboard.press("Control+z");
    await expectHeroX(page, 10);
    await openEditMenu(page);
    await expect(editMenuItem(page, /^Redo/)).toBeEnabled();
    await page.keyboard.press("Escape");
    await page.keyboard.press("Control+y");
    await expectHeroX(page, 555);
    await openEditMenu(page);
    await expect(editMenuItem(page, /^Undo/)).toBeEnabled();
    await page.keyboard.press("Escape");
    await page.keyboard.press("Control+z");
    await expectHeroX(page, 10);
  });
});
