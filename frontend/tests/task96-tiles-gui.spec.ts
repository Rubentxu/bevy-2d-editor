import { test, expect, type Page, type Locator } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task96-tiles-gui (TASK-96) — tile painting reachable from the GUI.
 *
 * Before the fix (verified in the UX3 walkthrough): a new level asset
 * carried `layers: []`, the Layers panel offered no tile type, there
 * was no GUI route to create a tile layer, and the TilesetPanel never
 * mounted in asset-authoring (its only mount was scene-mode outline),
 * so AC1/AC2/AC3 were all unreachable without fixtures.
 *
 * This spec drives the REAL journey only, by UI clicks/fills:
 *  1. Enter asset-authoring through the Tools menu (Project Asset
 *     Browser — the browser route) and toggle the Tileset Panel on
 *     from the same menu. The panel must mount in authoring (AC3).
 *  2. Create a tileset through the panel form (task75 pattern).
 *  3. Create a level scene asset through the ProjectAssetBrowser
 *     dialogs (name → role "level") and open it.
 *  4. Create a tile layer through the panel's tile-layer form with
 *     the tileset assigned; it must appear in the panel layers list
 *     (AC1) and, after reopening the asset, in the Layers tab count.
 *  5. Paint cells (1,1) and (2,1) and erase (1,1) through the panel
 *     cell controls. TASK-115: paint/erase record in the backend
 *     asset log, so the asset goes dirty and the authoring Save
 *     button enables (the panel no longer force-saves, which used
 *     to clear the log and break undo). Paint cell (3,1), revert it
 *     with Edit > Undo and reapply with Edit > Redo (menu route),
 *     erase (3,1) again, then save explicitly through the enabled
 *     Save button.
 *  6. Reload the page, reopen the level through the browser, and
 *     verify the layer and the surviving cell (2,1) are still there
 *     (AC2 persistence), cross-checked with a read-only bridge read.
 *
 * No asset or layer is seeded through the bridge: every mutation
 * goes through a visible control. Bridge reads at the end are
 * read-only cross-checks (task75/task80 pattern).
 *
 * Config: playwright.task96.config.ts (port 5282).
 */

const WASM_LOAD_TIMEOUT = 120_000;
const IMAGE_REF = "assets/tilesets/grass.png";
const TILESET_NAME = "t96-grass";
const LEVEL_NAME = "t96-level";
const LAYER_NAME = "Ground";

function log96(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK96[${name}] ` + JSON.stringify(data));
}

async function boot(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.waitForFunction(
    () =>
      typeof (window as any).__editorTest__.list_tilesets === "function" &&
      typeof (window as any).__editorTest__.paint_tile === "function" &&
      typeof (window as any).__editorTest__.erase_tile === "function" &&
      typeof (window as any).__editorTest__.create_scene_asset === "function" &&
      typeof (window as any).__editorTest__.get_asset_document_json === "function",
    undefined,
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.waitForTimeout(1000);
}

async function activeTestId(page: Page): Promise<string | null> {
  return page.evaluate(
    () => document.activeElement?.getAttribute("data-testid") ?? null,
  );
}

/** Assert real focus sits on the element named by `testId` (TASK-42 pattern). */
async function expectActive(page: Page, testId: string): Promise<void> {
  await expect.poll(() => activeTestId(page)).toBe(testId);
}

/**
 * Fill the open prompt dialog and confirm, retrying while the same
 * dialog step stays open: a re-render can reset the controlled input
 * between fill and click, which would submit an empty/wrong value.
 * Exits as soon as the dialog title changes (next step) or the dialog
 * closes, i.e. once the submit observably took effect.
 */
async function submitPromptStep(
  page: Page,
  title: string,
  value: string,
): Promise<void> {
  await expectActive(page, "prompt-dialog-input");
  const input = page.locator('[data-testid="prompt-dialog-input"]');
  const confirm = page.locator('[data-testid="prompt-dialog-confirm-btn"]');
  const error = page.locator('[data-testid="prompt-dialog-error"]');
  // Only (re)submit when the previous attempt observably did not
  // take effect: validation error shown, or the controlled input
  // lost the value to a re-render reset. While a submit is merely
  // in flight (dialog open, value intact, no error), wait: clicking
  // confirm again re-submits the same create, the duplicate rejects,
  // and the dialog wedges open (TASK-108 CI failure in task96).
  let submitted = false;
  await expect
    .poll(
      async () => {
        const currentTitle = await page
          .evaluate(
            () =>
              document.querySelector("#prompt-dialog-title")?.textContent ?? "",
          )
          .catch(() => "");
        if (currentTitle !== title) return true;
        const retry =
          !submitted ||
          (await error.isVisible().catch(() => false)) ||
          (await input.inputValue().catch(() => "")) !== value;
        if (!retry) return false;
        await input.fill(value);
        if ((await input.inputValue().catch(() => "")) !== value) return false;
        // Only a click that actually landed counts as submitted: a
        // timeout here means the button was not actionable yet (the
        // controlled value had not flushed), so the next poll retries.
        const landed = await confirm
          .click({ timeout: 2_000 })
          .then(() => true)
          .catch(() => false);
        if (landed) submitted = true;
        return false;
      },
      // 120s (TASK-121 local-authority calibration): the create submit
      // round-trip through the dev WASM exceeded 30s, then 60s, under
      // machine contention from unrelated sealed PipelineK test runs
      // sharing this host (task96/task98 timeouts; both pass isolated).
      // The predicate still requires real dialog closure — no assertion
      // weakened.
      { timeout: 120_000 },
    )
    .toBe(true);
}

/** Open a top-level menu by its trigger and return the dropdown. */
async function openMenu(page: Page, label: string): Promise<Locator> {
  const trigger = page.locator(
    `[data-testid="menu-${label.toLowerCase()}"] .menu-trigger`,
  );
  await expect(trigger).toBeVisible({ timeout: 30_000 });
  // Scope by menu label: another menu's dropdown may still be
  // visible (e.g. File right after clicking Load); accepting any
  // dropdown here would return the wrong menu and hang the next
  // menuitem click until the test timeout.
  const dropdown = page.locator(
    `[data-testid="menu-dropdown"][aria-label="${label} menu"]`,
  );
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

/** Enter asset-authoring through the real Tools menu route. */
async function enterAuthoring(page: Page): Promise<void> {
  const dropdown = await openMenu(page, "Tools");
  await dropdown
    .locator('[data-testid="menu-item-project-asset-browser"]')
    .click({ timeout: 15_000 });
  await expect(
    page.locator('[data-testid="project-asset-browser"]'),
  ).toBeVisible({
    timeout: 30_000,
  });
}

/** Toggle the Tileset Panel on through the Tools menu. */
async function toggleTilesetPanel(page: Page): Promise<Locator> {
  const dropdown = await openMenu(page, "Tools");
  await dropdown
    .locator('[data-testid="menu-item-tileset-panel"]')
    .click({ timeout: 15_000 });
  const panel = page.locator('[data-testid="tileset-panel"]');
  await panel.scrollIntoViewIfNeeded();
  await expect(panel).toBeVisible({ timeout: 30_000 });
  return panel;
}

/** Create the level asset through the ProjectAssetBrowser dialogs. */
async function createLevelViaBrowser(page: Page): Promise<Locator> {
  const browser = page.locator('[data-testid="project-asset-browser"]');
  await browser.locator('[data-testid="create-asset-btn"]').click();
  const nameDialog = page.locator('[data-testid="prompt-dialog"]');
  await expect(nameDialog).toBeVisible({ timeout: 10_000 });
  await submitPromptStep(page, "Create Scene Asset", LEVEL_NAME);
  // Step 2 of the create flow: role dialog (free text in this UI).
  await submitPromptStep(page, "Scene Asset Role", "level");

  const row = page
    .locator('[data-testid^="asset-row-"]')
    .filter({ hasText: LEVEL_NAME });
  await expect(row).toBeVisible({ timeout: 30_000 });
  return row;
}

async function paintCell(panel: Locator, x: number, y: number): Promise<void> {
  const xInput = panel.locator('[data-testid="tile-cell-x"]');
  const yInput = panel.locator('[data-testid="tile-cell-y"]');
  await xInput.fill(String(x));
  await expect(xInput).toHaveValue(String(x));
  await yInput.fill(String(y));
  await expect(yInput).toHaveValue(String(y));
  await panel.locator('[data-testid="tile-paint-cell-btn"]').click();
}

async function eraseCell(panel: Locator, x: number, y: number): Promise<void> {
  const xInput = panel.locator('[data-testid="tile-cell-x"]');
  const yInput = panel.locator('[data-testid="tile-cell-y"]');
  await xInput.fill(String(x));
  await expect(xInput).toHaveValue(String(x));
  await yInput.fill(String(y));
  await expect(yInput).toHaveValue(String(y));
  await panel.locator('[data-testid="tile-erase-cell-btn"]').click();
}

/** Undo through the Edit menu (TASK-115 AC2 route). Item testids live
 * in the dropdown; scope the locator there. */
async function editUndo(page: Page): Promise<void> {
  const dropdown = await openMenu(page, "Edit");
  await dropdown.locator('[data-testid="undo-btn"]').click({ timeout: 15_000 });
}

/** Redo through the Edit menu (TASK-115 AC2 route). */
async function editRedo(page: Page): Promise<void> {
  const dropdown = await openMenu(page, "Edit");
  await dropdown.locator('[data-testid="redo-btn"]').click({ timeout: 15_000 });
}

test.describe("TASK-96 tiles by GUI", () => {
  test("AC1+AC2+AC3: create tileset, level and tile layer in authoring, paint/erase cells, reload persists", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    await boot(page);

    // ── AC3: authoring route by browser menu; panel mounts there ──
    await enterAuthoring(page);
    const panel = await toggleTilesetPanel(page);
    await expect(panel).toContainText("Tilesets");
    log96("authoring-panel-mounted", {});

    // Tileset through the panel form itself (task75 pattern).
    await panel.getByRole("button", { name: /New Tileset/ }).click();
    await panel.getByPlaceholder("Name", { exact: true }).fill(TILESET_NAME);
    await expect(panel.getByPlaceholder("Name", { exact: true })).toHaveValue(
      TILESET_NAME,
    );
    await panel.getByPlaceholder(/Image path/).fill(IMAGE_REF);
    await expect(panel.getByPlaceholder(/Image path/)).toHaveValue(IMAGE_REF);
    await panel.getByRole("button", { name: "Create", exact: true }).click();
    await expect(
      panel.locator("ul li").filter({ hasText: TILESET_NAME }),
    ).toBeVisible({ timeout: 30_000 });
    log96("tileset-created", { name: TILESET_NAME });

    // Level asset through the ProjectAssetBrowser dialogs, then open.
    const levelRow = await createLevelViaBrowser(page);
    await levelRow.locator('[data-testid="asset-open-btn"]').click();
    await expect(
      page.locator('[data-testid="asset-authoring-view"]'),
    ).toBeVisible({
      timeout: 30_000,
    });
    await expect(page.locator('[data-testid="tab-layers"]')).toBeVisible({
      timeout: 30_000,
    });
    log96("level-opened", { name: LEVEL_NAME });

    // ── AC1: create the tile layer from the GUI, tileset assigned ──
    await panel.scrollIntoViewIfNeeded();
    const layerNameInput = panel.locator('[data-testid="tile-layer-name"]');
    await layerNameInput.fill(LAYER_NAME);
    await expect(layerNameInput).toHaveValue(LAYER_NAME);
    await panel
      .locator('[data-testid="tile-layer-tileset"]')
      .selectOption({ label: TILESET_NAME });
    await expect(layerNameInput).toHaveValue(LAYER_NAME);
    await panel.locator('[data-testid="tile-layer-create-btn"]').click();

    const layersList = panel.locator('[data-testid="tileset-layers-list"]');
    await expect(layersList).toBeVisible({ timeout: 30_000 });
    await expect(layersList).toContainText(LAYER_NAME);
    await expect(layersList).toContainText("tile");
    log96("tile-layer-created", { name: LAYER_NAME });

    // ── AC2: paint two cells, erase one, save ─────────────────────
    await expect(
      panel.locator('[data-testid="tile-paint-cell-btn"]'),
    ).toBeEnabled({
      timeout: 30_000,
    });
    await paintCell(panel, 1, 1);
    await expect(panel.locator('[data-testid="painted-cell-1-1"]')).toBeVisible(
      {
        timeout: 30_000,
      },
    );
    await paintCell(panel, 2, 1);
    await expect(panel.locator('[data-testid="painted-cell-2-1"]')).toBeVisible(
      {
        timeout: 30_000,
      },
    );
    log96("cells-painted", { cells: ["1,1", "2,1"] });

    await eraseCell(panel, 1, 1);
    await expect(panel.locator('[data-testid="painted-cell-1-1"]')).toHaveCount(
      0,
      {
        timeout: 30_000,
      },
    );
    await expect(
      panel.locator('[data-testid="painted-cell-2-1"]'),
    ).toBeVisible();
    log96("cell-erased", { erased: "1,1", surviving: "2,1" });

    // ── TASK-115 AC1: painting activates dirty, Save enables ────
    // (Before the fix the save button stayed disabled for 30 s+
    // post-paint because paint_tile's internal document commit reset
    // the session log it had just recorded into.)
    const saveBtn = page.locator('[data-testid="asset-save-btn"]');
    await expect(saveBtn).toBeEnabled({ timeout: 30_000 });
    log96("dirty-save-enabled", {});

    // ── TASK-115 AC2: Edit > Undo reverts a paint, Redo reapplies ──
    await paintCell(panel, 3, 1);
    await expect(panel.locator('[data-testid="painted-cell-3-1"]')).toBeVisible(
      { timeout: 30_000 },
    );
    await editUndo(page);
    await expect(panel.locator('[data-testid="painted-cell-3-1"]')).toHaveCount(
      0,
      { timeout: 30_000 },
    );
    await editRedo(page);
    await expect(panel.locator('[data-testid="painted-cell-3-1"]')).toBeVisible(
      { timeout: 30_000 },
    );
    log96("paint-undo-redo", { cell: "3,1" });
    // Restore the pre-undo final state so the persisted body below
    // holds exactly the surviving cell (2,1).
    await eraseCell(panel, 3, 1);
    await expect(panel.locator('[data-testid="painted-cell-3-1"]')).toHaveCount(
      0,
      { timeout: 30_000 },
    );

    // Persistence route (TASK-115): explicit save through the
    // now-enabled authoring Save button. Saving clears the asset
    // log, so the button disables again.
    await saveBtn.scrollIntoViewIfNeeded();
    await expect(saveBtn).toBeEnabled({ timeout: 30_000 });
    await saveBtn.click();
    await expect(saveBtn).toBeDisabled({ timeout: 30_000 });
    log96("saved-explicitly", {});

    // Note: the Layers tab count reads AppInner's assetDoc, which
    // useSceneAssets does not poll-refresh while an asset stays open
    // (and reopening the same asset is a no-op), so the count only
    // reflects bridge-side layer creation after a reopen/reload.
    // That post-reload Layers-tab assertion is below; pre-reload AC1
    // evidence is the panel layers list above.

    // ── AC2 persistence: full reload, reopen by GUI, cells survive ──
    await page.reload();
    await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
      timeout: WASM_LOAD_TIMEOUT,
    });
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    await page.waitForTimeout(1000);

    // The asset catalog is restored by Load Project after a fresh
    // page load (task41 pattern); without it the browser lists no
    // scene assets even though the saved bodies are in OPFS.
    const fileMenu = await openMenu(page, "File");
    await fileMenu.locator('[data-testid="load-btn"]').click();
    await page.waitForTimeout(2000);

    await enterAuthoring(page);
    const panel2 = await toggleTilesetPanel(page);
    const row2 = page
      .locator('[data-testid^="asset-row-"]')
      .filter({ hasText: LEVEL_NAME });
    await expect(row2).toBeVisible({ timeout: 30_000 });
    await row2.locator('[data-testid="asset-open-btn"]').click();
    await expect(
      page.locator('[data-testid="asset-authoring-view"]'),
    ).toBeVisible({
      timeout: 30_000,
    });

    const layersList2 = panel2.locator('[data-testid="tileset-layers-list"]');
    await expect(layersList2).toBeVisible({ timeout: 30_000 });
    await expect(layersList2).toContainText(LAYER_NAME);
    await layersList2
      .locator('[data-testid^="tileset-layer-row-"]')
      .filter({ hasText: LAYER_NAME })
      .click();

    await expect(
      panel2.locator('[data-testid="painted-cell-2-1"]'),
    ).toBeVisible({
      timeout: 30_000,
    });
    await expect(
      panel2.locator('[data-testid="painted-cell-1-1"]'),
    ).toHaveCount(0);
    await expect(page.locator('[data-testid="tab-layers"]')).toContainText(
      "Layers (1)",
      { timeout: 30_000 },
    );
    log96("persisted-after-reload", { surviving: "2,1", erased: "1,1" });

    // Read-only bridge cross-check: the persisted document body holds
    // exactly the surviving cell on the GUI-created tile layer.
    const check = await page.evaluate(
      async (args: { layer: string }) => {
        const w = window as any;
        const doc = JSON.parse(await (w as any).__editorTest__.get_asset_document_json());
        const layer = (doc.layers ?? []).find(
          (l: any) => l.kind === "tile" && l.name === args.layer,
        );
        const keys = layer ? Object.keys(layer.grid ?? {}) : [];
        const normalized = keys.map((k: string) => {
          const nums = k.match(/-?\d+/g) ?? [];
          return nums.length >= 2 ? `${nums[0]},${nums[1]}` : k;
        });
        const tilesetsRaw = await (w as any).__editorTest__.list_tilesets();
        const tilesets =
          typeof tilesetsRaw === "string"
            ? JSON.parse(tilesetsRaw)
            : tilesetsRaw;
        return {
          layerFound: !!layer,
          cells: normalized,
          tilesetId: layer?.tileset_id ?? "",
          tilesetIds: (Array.isArray(tilesets) ? tilesets : []).map(
            (t: any) => t.id,
          ),
        };
      },
      { layer: LAYER_NAME },
    );
    expect(check.layerFound).toBe(true);
    expect(check.cells).toEqual(["2,1"]);
    expect(check.tilesetIds).toContain(check.tilesetId);
    log96("bridge-cross-check", check);
  });
});
