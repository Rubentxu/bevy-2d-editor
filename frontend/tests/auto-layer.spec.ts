import { test, expect, type Page, type Locator } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * Auto Layer Panel (TASK-105 rescue).
 *
 * The original entry point, `[data-testid="auto-layer-panel-btn"]`, no
 * longer exists in `frontend/src` (0 hits). The real entry is the Tools
 * menu item "Auto Layer Panel" (`src/data/menus.ts`,
 * `handleToggleAutoLayer`; same handler as the "Toggle Auto Layer"
 * command), and the panel only mounts in asset-authoring mode with an
 * auto layer selected (`src/hooks/useAppModeController.tsx`): with no
 * auto layer in the open asset the product shows a `.tileset-panel`
 * placeholder ("No auto layers in this asset…") instead of
 * `.auto-layer-panel`.
 *
 * So each test seeds a level asset with a TileLayer + AutoLayer
 * through the existing bridges (task80 pattern; `save_scene_asset`
 * syncs the body cache the auto-layer exports read), opens it through
 * the Project Asset Browser (Tools menu route, task96 pattern), and
 * toggles the panel from the Tools menu with an ensured-open poll
 * (`openMenu`, task96 pattern). The seeded auto layer is stale by
 * construction (source generation 3 vs cache generation 0).
 *
 * Original assertions are preserved against the real surface:
 *  - "button appears" → the Tools menu entry is visible in
 *    asset-authoring (the topbar button itself is gone).
 *  - panel opens / Regenerate present / 3x3 grid with 9 cells /
 *    Add Rule present / no console errors when toggling — same
 *    selectors on `.auto-layer-panel`. Regenerate and Add Rule are
 *    also clicked and their effects asserted (stronger, not weaker).
 */

const WASM_LOAD_TIMEOUT = 120_000;
const ASSET_NAME = "task105-level";
const AUTO_LAYER_ID = "task105-auto";
const SOURCE_LAYER_ID = "task105-src";
const TILESET_ID = "task105-ts";
const AUTO_LAYER_NAME = "Task105 Auto";

const ALL_ANY_PATTERN = [
  ["any", "any", "any"],
  ["any", "any", "any"],
  ["any", "any", "any"],
];

/**
 * Navigate with a bounded retry on connection refusal. On shared dev
 * machines the Vite server on 5173 can be recycled by another run
 * between tests (the coverage inventory hit the same transient); the
 * next run's server then relaunches it. In CI the port is owned by
 * this run's webServer, so the retry never triggers. A server that
 * never comes back still fails honestly after the deadline.
 */
async function gotoWithServerRetry(page: Page): Promise<void> {
  const deadline = Date.now() + 180_000;
  for (;;) {
    try {
      await page.goto("/?skip-welcome=1", { timeout: 30_000 });
      return;
    } catch (e) {
      if (Date.now() >= deadline) throw e;
      await page.waitForTimeout(2_000);
    }
  }
}

async function boot(page: Page): Promise<void> {
  await gotoWithServerRetry(page);
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.waitForFunction(
    () =>
      typeof (window as any).__editorTest__.create_scene_asset === "function" &&
      typeof (window as any).__editorTest__.open_scene_asset === "function" &&
      typeof (window as any).__editorTest__.set_asset_document_wasm === "function" &&
      typeof (window as any).__editorTest__.save_scene_asset === "function",
    undefined,
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.waitForTimeout(1000);
}

/** Open a top-level menu by its trigger and return the dropdown. */
async function openMenu(page: Page, label: string): Promise<Locator> {
  const trigger = page.locator(
    `[data-testid="menu-${label.toLowerCase()}"] .menu-trigger`,
  );
  await expect(trigger).toBeVisible({ timeout: 30_000 });
  const dropdown = page.locator('[data-testid="menu-dropdown"]');
  // Ensure-open: the trigger is a toggle and hovering it schedules
  // an open after 200ms (MenuDropdown); a blind click can land
  // after that timer and toggle the menu closed on slow runners.
  // Click only while no dropdown is visible.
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

/**
 * Seed a level asset holding one source TileLayer (generation 3) and
 * one stale AutoLayer (cache generation 0) via the bridges — there is
 * no GUI route to create an auto layer. Returns the asset id.
 */
async function seedLevelWithAutoLayer(page: Page): Promise<string> {
  return page.evaluate(
    async (args: {
      assetName: string;
      autoLayerId: string;
      autoLayerName: string;
      sourceLayerId: string;
      tilesetId: string;
      allAnyPattern: string[][][];
    }): Promise<string> => {
      const w = window as any;
      const entry = JSON.parse(
        await (w as any).__editorTest__.create_scene_asset(args.assetName, "level"),
      );
      await (w as any).__editorTest__.open_scene_asset(entry.asset_id);
      const doc = {
        asset_id: entry.asset_id,
        logical_path: entry.logical_path,
        role: "level",
        version: 1,
        entities: [],
        layers: [
          {
            kind: "tile",
            id: args.sourceLayerId,
            name: "Source",
            tileset_id: args.tilesetId,
            grid: {
              "0,0": { tileset_id: args.tilesetId, local_index: 0 },
            },
            order: 0,
            generation: 3,
            grid_width: 50,
            grid_height: 50,
          },
          {
            kind: "auto",
            id: args.autoLayerId,
            name: args.autoLayerName,
            order: 1,
            source_layer_id: args.sourceLayerId,
            tileset_id: args.tilesetId,
            rules: [
              {
                pattern: args.allAnyPattern,
                output: [{ tileset_id: args.tilesetId, local_index: 0 }],
              },
            ],
            cached: {},
            source_generation: 0,
          },
        ],
      };
      await (w as any).__editorTest__.set_asset_document_wasm(JSON.stringify(doc));
      // Persist + sync the asset body cache keyed by logical_path —
      // the cache the auto-layer exports read.
      await (w as any).__editorTest__.save_scene_asset();
      return entry.asset_id as string;
    },
    {
      assetName: ASSET_NAME,
      autoLayerId: AUTO_LAYER_ID,
      autoLayerName: AUTO_LAYER_NAME,
      sourceLayerId: SOURCE_LAYER_ID,
      tilesetId: TILESET_ID,
      allAnyPattern: ALL_ANY_PATTERN,
    },
  );
}

/**
 * Enter asset-authoring on the seeded asset through the real Tools
 * menu route (Project Asset Browser → asset row → Open).
 */
async function enterAuthoringOnSeeded(page: Page, assetId: string): Promise<void> {
  const dropdown = await openMenu(page, "Tools");
  await dropdown
    .locator('[data-testid="menu-item-project-asset-browser"]')
    .click();
  await expect(page.locator('[data-testid="project-asset-browser"]')).toBeVisible({
    timeout: 30_000,
  });
  // The browser catalog poll picks up the bridge-seeded entry.
  const row = page.locator(`[data-testid="asset-row-${assetId}"]`);
  await expect(row).toBeVisible({ timeout: 90_000 });
  await row.locator('[data-testid="asset-open-btn"]').click();
  await expect(page.locator('[data-testid="asset-authoring-view"]')).toBeVisible({
    timeout: 60_000,
  });
}

/** Toggle the Auto Layer panel through the Tools menu item. */
async function toggleAutoLayerPanel(page: Page): Promise<void> {
  const dropdown = await openMenu(page, "Tools");
  await dropdown
    .getByRole("menuitem", { name: "Auto Layer Panel", exact: true })
    .click();
}

/** Seed, enter asset-authoring, open the panel via the menu. */
async function openAutoLayerPanel(page: Page): Promise<Locator> {
  const assetId = await seedLevelWithAutoLayer(page);
  await enterAuthoringOnSeeded(page, assetId);
  await toggleAutoLayerPanel(page);
  const panel = page.locator(".auto-layer-panel");
  await expect(panel).toBeVisible({ timeout: 15_000 });
  return panel;
}

test.describe("Auto Layer Panel", { tag: ["@domain"] }, () => {
  test.beforeEach(async ({ page }) => {
    await boot(page);
  });

  test("Auto Layer entry appears in Tools menu in asset-authoring", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    const assetId = await seedLevelWithAutoLayer(page);
    await enterAuthoringOnSeeded(page, assetId);

    // The real entry surface: the Tools menu item (the former topbar
    // button with data-testid auto-layer-panel-btn no longer exists).
    const dropdown = await openMenu(page, "Tools");
    const menuItem = dropdown.getByRole("menuitem", {
      name: "Auto Layer Panel",
      exact: true,
    });
    await expect(menuItem).toBeVisible();
    await expect(menuItem).toBeEnabled();
  });

  test("Auto Layer panel opens when menu item is clicked", async ({ page }) => {
    test.setTimeout(600_000);
    const panel = await openAutoLayerPanel(page);
    await expect(panel).toContainText(`Auto Layer: ${AUTO_LAYER_NAME}`);
  });

  test("Regenerate button is present in Auto Layer panel", async ({ page }) => {
    test.setTimeout(600_000);
    const panel = await openAutoLayerPanel(page);

    // Seeded stale: the banner (with its own Regenerate) is showing.
    await expect(panel.locator(".stale-banner")).toBeVisible({
      timeout: 15_000,
    });
    // The Regenerate button should be present within the panel
    // (stale banner + rule actions both carry .regen-btn).
    const regenBtn = panel.locator("button.regen-btn").first();
    await expect(regenBtn).toBeVisible();

    // Exercising it regenerates the layer: stale banner clears.
    await regenBtn.click();
    await expect(panel.locator(".stale-banner")).toBeHidden({
      timeout: 30_000,
    });
    await expect(panel.locator(".auto-layer-error")).toHaveCount(0);
  });

  test("Pattern grid is rendered when auto layer is selected", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    const panel = await openAutoLayerPanel(page);

    // The 3x3 pattern grid should be rendered
    const patternGrid = panel.locator(".pattern-grid");
    await expect(patternGrid).toBeVisible();

    // Should have 9 cells (3x3)
    const cells = patternGrid.locator(".pattern-cell");
    await expect(cells).toHaveCount(9);
  });

  test("Add Rule button is present", async ({ page }) => {
    test.setTimeout(600_000);
    const panel = await openAutoLayerPanel(page);

    // The Add Rule button should be present
    const addRuleBtn = panel.getByRole("button", { name: "+ Add Rule" });
    await expect(addRuleBtn).toBeVisible();

    // Exercising it appends a rule through the panel.
    await expect(panel).toContainText("Rules (1)");
    await addRuleBtn.click();
    await expect(panel).toContainText("Rules (2)", { timeout: 15_000 });
    await expect(panel.locator(".auto-layer-error")).toHaveCount(0);
  });

  test("no console errors when toggling Auto Layer panel", async ({ page }) => {
    test.setTimeout(600_000);
    // Seed + enter authoring first so only the toggling under test
    // (panel mount/unmount effects included) falls in scope.
    const assetId = await seedLevelWithAutoLayer(page);
    await enterAuthoringOnSeeded(page, assetId);

    const errors: string[] = [];
    page.on("console", (msg) => {
      if (msg.type() === "error") {
        errors.push(msg.text());
      }
    });

    // Open the Auto Layer panel through the Tools menu
    await toggleAutoLayerPanel(page);
    const panel = page.locator(".auto-layer-panel");
    await expect(panel).toBeVisible({ timeout: 15_000 });

    // Close the panel through the same menu item
    await toggleAutoLayerPanel(page);
    await expect(panel).toBeHidden({ timeout: 15_000 });
    await page.waitForTimeout(500);

    // Filter out known non-critical errors (e.g., WASM loading warnings)
    const criticalErrors = errors.filter(
      (e) => !e.includes("WASM") && !e.includes("WebGL") && !e.includes("deprecated")
    );

    expect(criticalErrors).toHaveLength(0);
  });
});
