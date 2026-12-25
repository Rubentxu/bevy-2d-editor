import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task83-world-workspace (TASK-83) — World Workspace usable end to end.
 *
 * Real GUI journey only (bridge calls solely seed fixture scene assets
 * and boot waits; every world action goes through the UI):
 *
 *  - View > World Workspace lands on the empty state, which now offers
 *    Create World (previously a dead end that only sent the user back
 *    to the same menu).
 *  - Create a world, add two levels from existing scene assets, see the
 *    dirty indicator turn to "Unsaved changes".
 *  - Connecting a level to itself surfaces the cause in the role=alert
 *    banner; a valid connect renders the link.
 *  - Save clears dirty; a full page reload reopens the world with
 *    levels and links persisted.
 *  - Removing the link marks dirty again; save + reload keeps it gone.
 *  - Delete World (with inline confirm) returns to the empty state.
 *
 * Config: playwright.task83.config.ts (port 5267).
 */

const WASM_LOAD_TIMEOUT = 120_000;
const WORLD_NAME = "task83-world";

async function boot(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.waitForFunction(
    () =>
      typeof (window as any).__editorTest__.create_scene_asset === "function" &&
      typeof (window as any).__setEditorMode === "function",
    undefined,
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.waitForTimeout(1000);
}

/**
 * Hydrate the project from OPFS through the real File > Load Project
 * menu. Required after a page reload: the engine boots with empty
 * in-memory catalogs (start_engine) and `load_project` is the app's
 * only OPFS hydration path — it rebuilds the world catalog from
 * project.json, without which list/load world cannot see persisted
 * worlds. This is pre-existing app behaviour for every catalog, not
 * a World Workspace shortcut.
 */
/**
 * Ensure-open poll scoped by the menu aria-label: the trigger is a
 * toggle and hovering it schedules an open after 200ms, so a blind
 * click can toggle the menu closed on slow runners.
 */
async function openMenuDropdown(page: Page, menuTestId: string, label: string) {
  const trigger = page.locator(`[data-testid="${menuTestId}"] .menu-trigger`);
  const dropdown = page.locator(
    `[data-testid="menu-dropdown"][aria-label="${label} menu"]`,
  );
  await expect(trigger).toBeVisible({ timeout: 30_000 });
  await expect
    .poll(
      async () => {
        if (await dropdown.isVisible()) return true;
        await expect(trigger).toBeVisible();
        await trigger.click({ timeout: 5_000 }).catch(() => undefined);
        return dropdown.isVisible();
      },
      { timeout: 30_000 },
    )
    .toBe(true);
  return dropdown;
}

async function loadProjectViaMenu(page: Page): Promise<void> {
  const dropdown = await openMenuDropdown(page, "menu-file", "File");
  const loadBtn = dropdown.locator('[data-testid="load-btn"]');
  await expect(loadBtn).toBeVisible();
  await loadBtn.click();
  await page.waitForTimeout(1000);
}

async function openWorldViaMenu(page: Page): Promise<void> {
  const dropdown = await openMenuDropdown(page, "menu-view", "View");
  const item = dropdown.locator('[data-testid="menu-world-workspace"]');
  await expect(item).toBeVisible();
  await item.click();
  await expect(page.locator(".world-workspace")).toBeVisible({
    timeout: 15_000,
  });
}

/**
 * Seed fixture scene assets through the bridge. Retries because the
 * first page load can race the vite wasm-pack build: the plugin
 * finishes building the WASM glue after the initial HTML loads and
 * triggers a full reload, so bridge functions may be briefly absent
 * (observed 2026-12-13 on a cold server). Duplicate-path errors are
 * tolerated so a retry after a partial seed stays idempotent.
 */
async function seedLevelAssets(page: Page): Promise<void> {
  let lastError: unknown = null;
  for (let attempt = 0; attempt < 4; attempt++) {
    try {
      await page.waitForFunction(
        () => typeof (window as any).__editorTest__.create_scene_asset === "function",
        undefined,
        { timeout: 60_000 },
      );
      await page.evaluate(async () => {
        for (const name of ["task83-level-a", "task83-level-b"]) {
          try {
            await (window as any).__editorTest__.create_scene_asset(name, "level");
          } catch (e) {
            if (!String(e).includes("Duplicate")) throw e;
          }
        }
      });
      return;
    } catch (e) {
      lastError = e;
      await page.waitForTimeout(2_000);
    }
  }
  throw lastError;
}

async function addLevelViaGui(page: Page, assetRef: string): Promise<void> {
  const select = page.locator('[data-testid="world-add-level-select"]');
  await expect(select.locator("option", { hasText: assetRef })).toHaveCount(1, {
    timeout: 15_000,
  });
  await select.selectOption(assetRef);
  await page.locator('[data-testid="world-add-level-btn"]').click();
}

test.describe("TASK-83 World Workspace end to end", () => {
  test("create → add levels → connect → save → reload persists → remove link persists", async ({
    page,
  }) => {
    await boot(page);

    // Seed two existing scene assets the GUI can add as levels.
    await seedLevelAssets(page);

    // Empty state offers creation (AC1).
    await openWorldViaMenu(page);
    await expect(page.locator('[data-testid="world-create-name"]')).toBeVisible(
      { timeout: 15_000 },
    );
    await page.locator('[data-testid="world-create-name"]').fill(WORLD_NAME);
    await page.locator('[data-testid="world-create-btn"]').click();

    await expect(page.locator(".world-workspace__toolbar-title")).toContainText(
      WORLD_NAME,
      { timeout: 15_000 },
    );
    await expect(
      page.locator('[data-testid="world-dirty-indicator"]'),
    ).toContainText("Saved");

    // Add two levels from the seeded scene assets (AC2).
    await addLevelViaGui(page, "task83-level-a");
    await expect(page.locator(".world-workspace__level")).toHaveCount(1, {
      timeout: 15_000,
    });
    await expect(
      page.locator('[data-testid="world-dirty-indicator"]'),
    ).toContainText("Unsaved changes");

    await addLevelViaGui(page, "task83-level-b");
    await expect(page.locator(".world-workspace__level")).toHaveCount(2, {
      timeout: 15_000,
    });

    // Self-connect is rejected with the cause visible (AC3 error pattern).
    await page.selectOption(
      '[data-testid="world-connect-from"]',
      "task83-level-a",
    );
    await page.selectOption(
      '[data-testid="world-connect-to"]',
      "task83-level-a",
    );
    await page.locator('[data-testid="world-connect-btn"]').click();
    const errorBanner = page.locator('[data-testid="world-workspace-error"]');
    await expect(errorBanner).toBeVisible({ timeout: 15_000 });
    await expect(errorBanner).toContainText("different");
    await errorBanner.getByRole("button", { name: "Dismiss" }).click();
    await expect(errorBanner).not.toBeVisible();

    // Connect A → B for real.
    await page.selectOption(
      '[data-testid="world-connect-to"]',
      "task83-level-b",
    );
    await page.selectOption('[data-testid="world-connect-direction"]', "east");
    await page.locator('[data-testid="world-connect-btn"]').click();
    await expect(page.locator(".world-workspace__status")).toContainText(
      "1 link",
      {
        timeout: 15_000,
      },
    );
    await expect(
      page.locator(".world-workspace__arrows path[marker-end]"),
    ).toHaveCount(1, { timeout: 15_000 });

    // Save clears dirty (AC1/AC3).
    await page.locator('[data-testid="world-save-btn"]').click();
    await expect(
      page.locator('[data-testid="world-dirty-indicator"]'),
    ).toContainText("Saved", { timeout: 15_000 });
    await expect(page.locator('[data-testid="world-save-btn"]')).toBeDisabled();

    // Full reload: world, levels and link persist (AC3). Load Project
    // hydrates the in-memory catalogs from OPFS (see helper doc).
    await boot(page);
    await loadProjectViaMenu(page);
    await openWorldViaMenu(page);
    await expect(page.locator(".world-workspace__toolbar-title")).toContainText(
      WORLD_NAME,
      { timeout: 15_000 },
    );
    await expect(page.locator(".world-workspace__level")).toHaveCount(2, {
      timeout: 15_000,
    });
    await expect(page.locator(".world-workspace__status")).toContainText(
      "1 link",
      {
        timeout: 15_000,
      },
    );

    // Remove the link through the GUI, save, and reload again (AC2/AC3).
    await page
      .locator(
        '[data-testid="world-remove-link-link-task83-level-a-task83-level-b"]',
      )
      .click();
    await expect(page.locator(".world-workspace__status")).toContainText(
      "0 links",
      {
        timeout: 15_000,
      },
    );
    await expect(
      page.locator('[data-testid="world-dirty-indicator"]'),
    ).toContainText("Unsaved changes");
    await page.locator('[data-testid="world-save-btn"]').click();
    await expect(
      page.locator('[data-testid="world-dirty-indicator"]'),
    ).toContainText("Saved", { timeout: 15_000 });

    await boot(page);
    await loadProjectViaMenu(page);
    await openWorldViaMenu(page);
    await expect(page.locator(".world-workspace__toolbar-title")).toContainText(
      WORLD_NAME,
      { timeout: 15_000 },
    );
    await expect(page.locator(".world-workspace__level")).toHaveCount(2, {
      timeout: 15_000,
    });
    await expect(page.locator(".world-workspace__status")).toContainText(
      "0 links",
      {
        timeout: 15_000,
      },
    );
  });

  test("delete world from the GUI returns to the empty state", async ({
    page,
  }) => {
    await boot(page);
    await openWorldViaMenu(page);
    await page
      .locator('[data-testid="world-create-name"]')
      .fill("task83-delete-me");
    await page.locator('[data-testid="world-create-btn"]').click();
    await expect(page.locator(".world-workspace__toolbar-title")).toContainText(
      "task83-delete-me",
      { timeout: 15_000 },
    );

    await page.locator('[data-testid="world-delete-btn"]').click();
    await expect(
      page.locator('[data-testid="world-delete-confirm-btn"]'),
    ).toBeVisible();
    await page.locator('[data-testid="world-delete-confirm-btn"]').click();

    await expect(page.locator('[data-testid="world-create-name"]')).toBeVisible(
      {
        timeout: 15_000,
      },
    );
    await expect(
      page.locator('[data-testid="world-create-btn"]'),
    ).toBeVisible();
  });
});
