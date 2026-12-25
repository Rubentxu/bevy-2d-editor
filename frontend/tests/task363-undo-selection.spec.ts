import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task363-undo-selection (TASK-363) — Ctrl+Z/Ctrl+Y revert the edited
 * value WITHOUT dropping the selection: the entity stays selected in
 * the Hierarchy, the Inspector stays open on it showing the reverted
 * value, and no manual reselect is needed after undo/redo. The
 * selection is dropped only when the undone operation removes the
 * entity itself (undoing its creation), which must read as the
 * intentional "No entity selected" empty state.
 *
 * Scenario seeded through the bridge (test setup only); every
 * interaction after that is the real user path (hierarchy click,
 * Inspector field edit, keyboard shortcuts). The bridge snapshot is
 * used solely to cross-check the observable document state.
 *
 * Config: playwright.task363.config.ts (port 53163).
 */

const WASM_LOAD_TIMEOUT = 120_000;
const ENTITY_ID = "t363-hero";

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
        scene_id: "task363-undo-selection",
        name: "Task363 Undo Selection",
        entities: [
          {
            id: entityId,
            name: "UndoSelectionHero",
            components: [
              { type_id: "editor.Name", values: { name: "UndoSelectionHero" } },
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

async function openEditMenu(page: Page): Promise<void> {
  // Ensure-open poll, same rationale as task92-menu-undo: the trigger
  // is a toggle and hovering schedules an open after 200ms, so a
  // blind click can land after the timer and close it again.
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

/**
 * The shortcut handler gates on the React log state, which lags the
 * bridge snapshot by a poll cycle: sync on the observable menu
 * availability, then close the menu by clicking its trigger again
 * (task92 precedent for the sync). Escape must NOT be used to close
 * here: the app's global Escape handler clears the selection
 * (App.tsx), which would defeat this spec's selection assertions.
 * With the trigger focused (a button, not a text input) the Ctrl+Z /
 * Ctrl+Y shortcuts run normally.
 */
async function syncMenuItemEnabledAndClose(
  page: Page,
  name: RegExp,
): Promise<void> {
  await openEditMenu(page);
  await expect(page.getByRole("menuitem", { name })).toBeEnabled();
  await page.locator('[data-testid="menu-edit"] .menu-trigger').click();
  // Move off the trigger so its hover-open timer cannot reopen the menu.
  await page.mouse.move(10, 10);
  await expect(
    page.locator('[data-testid="menu-dropdown"][aria-label="Edit menu"]'),
  ).toBeHidden({ timeout: 5_000 });
}

async function expectHeroSelectedWithFieldValue(
  page: Page,
  expected: string,
): Promise<void> {
  await expect(
    page.locator(`[data-testid="hierarchy-entity-${ENTITY_ID}"]`),
  ).toHaveAttribute("aria-selected", "true");
  const field = page.locator('[data-testid="field-translation-x"]');
  await expect(field).toBeVisible();
  await expect(field).toHaveValue(expected);
  await expect(page.getByText("No entity selected")).toHaveCount(0);
}

test.describe("TASK-363 undo/redo keeps the selection", () => {
  test.beforeEach(async ({ page }) => {
    await boot(page);
  });

  test("Ctrl+Z/Ctrl+Y revert and reapply translation.x with selection and Inspector intact", async ({
    page,
  }) => {
    await seedHero(page);
    await expectHeroX(page, 10);

    // Select in the Hierarchy; the Inspector opens on the entity.
    await page.locator(`[data-testid="hierarchy-entity-${ENTITY_ID}"]`).click();
    await expectHeroSelectedWithFieldValue(page, "10");

    // One real edit through the Inspector field (Tab commits on blur).
    const field = page.locator('[data-testid="field-translation-x"]');
    await field.fill("555");
    await page.keyboard.press("Tab");
    await expectHeroX(page, 555);
    await expectHeroSelectedWithFieldValue(page, "555");

    // AC1: Ctrl+Z reverts the value in the document AND in the open
    // Inspector, with the entity still selected — no reselect.
    await syncMenuItemEnabledAndClose(page, /^Undo/);
    await page.keyboard.press("Control+z");
    await expectHeroX(page, 10);
    await expectHeroSelectedWithFieldValue(page, "10");

    // AC2: Ctrl+Y reapplies it, again keeping the selection.
    await syncMenuItemEnabledAndClose(page, /^Redo/);
    await page.keyboard.press("Control+y");
    await expectHeroX(page, 555);
    await expectHeroSelectedWithFieldValue(page, "555");
  });

  test("undoing the selected entity's creation clears the selection to the empty state", async ({
    page,
  }) => {
    await seedHero(page);

    // Create a second entity through the real Add button; creation
    // selects it (handleCreateEntity), so it is the selected entity.
    await page.locator('[data-testid="add-entity-btn"]').click();
    await page.waitForFunction(
      (heroId) => {
        const raw = (window as any).__editorTest__.get_scene_snapshot?.();
        const doc = typeof raw === "string" ? JSON.parse(raw) : raw;
        return (
          Array.isArray(doc?.entities) &&
          doc.entities.some((e: any) => e.id !== heroId)
        );
      },
      ENTITY_ID,
      { timeout: 10_000 },
    );
    const createdId = await page.evaluate((heroId) => {
      const raw = (window as any).__editorTest__.get_scene_snapshot?.();
      const doc = typeof raw === "string" ? JSON.parse(raw) : raw;
      return doc.entities.find((e: any) => e.id !== heroId)?.id as string;
    }, ENTITY_ID);
    expect(createdId).toBeTruthy();

    const createdRow = page.locator(
      `[data-testid="hierarchy-entity-${createdId}"]`,
    );
    await createdRow.click();
    await expect(createdRow).toHaveAttribute("aria-selected", "true");
    await expect(page.getByText("No entity selected")).toHaveCount(0);

    // AC3: undo removes the created entity itself — the selection
    // must clear intentionally ("No entity selected"), and the kept
    // hero must NOT become selected implicitly.
    await syncMenuItemEnabledAndClose(page, /^Undo/);
    await page.keyboard.press("Control+z");
    await expect(createdRow).toHaveCount(0);
    await expect(page.getByText("No entity selected")).toBeVisible();
    await expect(
      page.locator(`[data-testid="hierarchy-entity-${ENTITY_ID}"]`),
    ).toHaveAttribute("aria-selected", "false");
  });
});
