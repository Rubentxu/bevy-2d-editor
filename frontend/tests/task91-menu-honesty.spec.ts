import { expect, type Page, test } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * TASK-91 — menu honesty: no File/View/Run item sits permanently
 * disabled with no handler and no explanation.
 *
 * Decisions under test (verified against the bridge before wiring):
 *  - File → Quit (browser): REMOVED. A browser tab has no real quit
 *    action, so the item could only ever be dead decoration.
 *  - View → Toggle Tools (F7): WIRED to the real bottom-dock toggle
 *    (`dock.toggleBottom()`, the same route the F7 shortcut drives in
 *    useKeyboardShortcuts). Proven here by UI: the click hides/shows
 *    the bottom dock.
 *  - Run → Pause/Step: REMOVED. The bridge exposes only
 *    enter_play_mode/exit_play_mode at session level; pause exists
 *    only per animation clip (Inspector clip section). No global
 *    preview pause/step route exists to wire honestly.
 *
 * Every remaining File/Run item must be enabled in the fresh scene
 * state (each carries a real handler), and the wired View toggles
 * must be enabled too.
 */

const openMenu = async (page: Page, label: string) => {
  await page.click(`[data-testid="menu-${label}"] .menu-trigger`);
  return page.locator('[data-testid="menu-dropdown"]');
};

test.describe("TASK-91 menu honesty", () => {
  test.beforeEach(async ({ page }) => {
    await page.goto("/?skip-welcome=1");
    await waitForEditorReady(page);
  });

  test("File: Quit is gone and every item is enabled", async ({ page }) => {
    const dropdown = await openMenu(page, "file");
    await expect(dropdown).toBeVisible();

    // Retired item: honest absence, not a disabled placeholder.
    await expect(
      dropdown.getByRole("menuitem", { name: /Quit/ }),
    ).toHaveCount(0);

    // Each remaining item carries a real handler, so none may sit
    // disabled in the fresh state.
    const items = dropdown.getByRole("menuitem");
    expect(await items.count()).toBeGreaterThan(0);
    for (let i = 0; i < (await items.count()); i += 1) {
      await expect(items.nth(i)).toBeEnabled();
    }

    await page.keyboard.press("Escape");
  });

  test("View: Toggle Tools is wired and toggles the bottom dock by UI", async ({
    page,
  }) => {
    const bottomDock = page.locator('[data-testid="dock-bottom"]');
    await expect(bottomDock).toBeVisible();

    const dropdown = await openMenu(page, "view");
    await expect(dropdown).toBeVisible();

    const toggleTools = page.getByTestId("menu-toggle-tools");
    await expect(toggleTools).toBeVisible();
    await expect(toggleTools).toBeEnabled();
    // Sibling toggles stay honest too (real handlers wired by AppShell).
    await expect(
      dropdown.getByRole("menuitem", { name: /Toggle Assets/ }),
    ).toBeEnabled();
    await expect(
      dropdown.getByRole("menuitem", { name: /Fullscreen Viewport/ }),
    ).toBeEnabled();
    await expect(
      dropdown.getByRole("menuitem", { name: /Reset Layout/ }),
    ).toBeEnabled();

    // Real action: clicking hides the bottom dock.
    await toggleTools.click();
    await expect(bottomDock).toBeHidden();

    // And clicking again brings it back — the F7 route, by menu.
    await openMenu(page, "view");
    await page.getByTestId("menu-toggle-tools").click();
    await expect(bottomDock).toBeVisible();
  });

  test("Run: Pause/Step are gone and Play is enabled", async ({ page }) => {
    const dropdown = await openMenu(page, "run");
    await expect(dropdown).toBeVisible();

    await expect(
      dropdown.getByRole("menuitem", { name: /^Pause$/ }),
    ).toHaveCount(0);
    await expect(
      dropdown.getByRole("menuitem", { name: /^Step$/ }),
    ).toHaveCount(0);

    const items = dropdown.getByRole("menuitem");
    await expect(items).toHaveCount(1);
    await expect(
      dropdown.getByRole("menuitem", { name: /Play/ }),
    ).toBeEnabled();

    await page.keyboard.press("Escape");
  });
});
