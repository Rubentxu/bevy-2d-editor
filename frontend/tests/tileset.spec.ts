import { test, expect, type Locator, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

const WASM_LOAD_TIMEOUT = 120_000;

/** Open a top-level menu by its trigger and return the dropdown.
 * Mirrors the task117 helper: the trigger is a toggle and hovering it
 * schedules an open after 200ms, so click only while no dropdown is
 * visible. */
async function openMenu(page: Page, label: string): Promise<Locator> {
  const trigger = page.locator(
    `[data-testid="menu-${label.toLowerCase()}"] .menu-trigger`,
  );
  await expect(trigger).toBeVisible({ timeout: 30_000 });
  const dropdown = page.locator(
    `[data-testid="menu-dropdown"][aria-label="${label} menu"]`,
  );
  await expect
    .poll(
      async () => {
        if (await dropdown.isVisible()) return true;
        await trigger.click({ timeout: 5_000 }).catch(() => undefined);
        return dropdown.isVisible();
      },
      { timeout: 30_000 },
    )
    .toBe(true);
  return dropdown;
}

test("create and list tileset", { tag: ["@domain"] }, async ({ page }) => {
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  // The welcome overlay can remain in the DOM and intercepts pointer
  // events; remove it defensively (task31 pattern).
  await page.evaluate(() => {
    document.querySelector('[data-testid="welcome-overlay"]')?.remove();
  });

  // The tileset panel mounts in asset-authoring mode (AppShell/tile
  // surface); there is no data-testid="tileset-panel-btn". Enter
  // authoring through the real Tools menu route (task117 pattern),
  // then toggle the panel on from the same menu.
  const toolsMenu = await openMenu(page, "Tools");
  await toolsMenu
    .locator('[data-testid="menu-item-project-asset-browser"]')
    .click();
  await expect(
    page.locator('[data-testid="project-asset-browser"]'),
  ).toBeVisible({ timeout: 30_000 });

  const toolsMenu2 = await openMenu(page, "Tools");
  await toolsMenu2.locator('[data-testid="menu-item-tileset-panel"]').click();
  const panel = page.locator('[data-testid="tileset-panel"]');
  await panel.scrollIntoViewIfNeeded();
  await expect(panel).toBeVisible({ timeout: 30_000 });

  // Create a new tileset through the panel's own form. Placeholders
  // are the product's current ones ("Image path" is a prefix of the
  // longer hint text, matched by substring).
  await panel.locator('button:has-text("+ New Tileset")').click();
  await panel.getByPlaceholder("Name", { exact: true }).fill("Grass Tileset");
  await panel.getByPlaceholder("Image path").fill("assets/tilesets/grass.png");
  await panel.getByPlaceholder("Tile W", { exact: true }).fill("16");
  await panel.getByPlaceholder("Tile H", { exact: true }).fill("16");
  await panel.getByPlaceholder("Columns", { exact: true }).fill("16");
  await panel.locator("button", { hasText: "Create" }).click();

  // Verify tileset appears in list
  await expect(
    panel.locator("li", { hasText: "Grass Tileset" }),
  ).toBeVisible({ timeout: 30_000 });
});
