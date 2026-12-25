import { test, expect, type Page, type Locator } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task98-layers-tile-row (TASK-98) — the tile layer created from the
 * GUI (TASK-96 form) appears as a row in the Layers panel of
 * AssetAuthoringView.
 *
 * Before the fix (TASK-96 residual limitation 2): the backend list
 * (`list_scene_instance_layers_wasm`) omitted Tile/Auto/IntGrid kinds
 * and the view rendered no tile rows, so the panel stayed empty even
 * though the layer existed (visible in the TilesetPanel list and in
 * the Layers tab counter).
 *
 * This spec drives the REAL journey only, by UI clicks/fills:
 *  1. Enter asset-authoring through the Tools menu and toggle the
 *     Tileset Panel on (task96 pattern).
 *  2. Create a tileset through the panel form, create a level scene
 *     asset through the ProjectAssetBrowser dialogs, open it.
 *  3. Create the tile layer through the TilesetPanel tile-layer form
 *     (TASK-96) and paint one cell.
 *  4. Reload + Load Project + reopen by GUI (the authoring document
 *     prop only refreshes across a reload — task96 finding), open
 *     the Layers tab: the tile layer must appear as a row showing
 *     its name and type (AC1).
 *  5. Click the tile row: the detail shows real state (tileset,
 *     painted-tile count) with an explicit read-only note and no
 *     inert Delete control (AC2).
 *  6. Regression: a Scene Instance layer created from the Layers
 *     panel form still appears with its Delete control, selects
 *     without the read-only note, and deletes cleanly (AC3).
 *
 * Bridge calls are read-only cross-checks at the end (task96
 * pattern); every mutation goes through a visible control.
 *
 * Config: playwright.task98.config.ts (port 5283).
 */

const WASM_LOAD_TIMEOUT = 120_000;
const IMAGE_REF = "assets/tilesets/grass.png";
const TILESET_NAME = "t98-grass";
const LEVEL_NAME = "t98-level";
const TILE_LAYER_NAME = "Ground-t98";
const SCENE_LAYER_NAME = "Actors-t98";

function log98(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK98[${name}] ` + JSON.stringify(data));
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
      typeof (window as any).__editorTest__.create_scene_asset === "function" &&
      typeof (window as any).__editorTest__.get_asset_document_json === "function" &&
      typeof (window as any).__editorTest__.list_scene_instance_layers_wasm === "function",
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
  // visible; accepting any dropdown would return the wrong menu.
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
    .click();
  await expect(
    page.locator('[data-testid="project-asset-browser"]'),
  ).toBeVisible({ timeout: 30_000 });
}

/** Toggle the Tileset Panel on through the Tools menu. */
async function toggleTilesetPanel(page: Page): Promise<Locator> {
  const dropdown = await openMenu(page, "Tools");
  await dropdown.locator('[data-testid="menu-item-tileset-panel"]').click();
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
  await submitPromptStep(page, "Scene Asset Role", "level");

  const row = page
    .locator('[data-testid^="asset-row-"]')
    .filter({ hasText: LEVEL_NAME });
  await expect(row).toBeVisible({ timeout: 30_000 });
  return row;
}

test.describe("TASK-98 tile row in Layers panel", () => {
  test("AC1+AC2+AC3: GUI-created tile layer appears in AssetAuthoringView Layers with honest read-only detail", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    await boot(page);

    // ── Setup through the real GUI (TASK-96 journey) ──────────────
    await enterAuthoring(page);
    const panel = await toggleTilesetPanel(page);
    await expect(panel).toContainText("Tilesets");
    log98("authoring-panel-mounted", {});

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
    log98("tileset-created", { name: TILESET_NAME });

    const levelRow = await createLevelViaBrowser(page);
    await levelRow.locator('[data-testid="asset-open-btn"]').click();
    await expect(
      page.locator('[data-testid="asset-authoring-view"]'),
    ).toBeVisible({ timeout: 30_000 });
    await expect(page.locator('[data-testid="tab-layers"]')).toBeVisible({
      timeout: 30_000,
    });
    log98("level-opened", { name: LEVEL_NAME });

    await panel.scrollIntoViewIfNeeded();
    const tileLayerNameInput = panel.locator('[data-testid="tile-layer-name"]');
    await tileLayerNameInput.fill(TILE_LAYER_NAME);
    await expect(tileLayerNameInput).toHaveValue(TILE_LAYER_NAME);
    await panel
      .locator('[data-testid="tile-layer-tileset"]')
      .selectOption({ label: TILESET_NAME });
    await expect(tileLayerNameInput).toHaveValue(TILE_LAYER_NAME);
    await panel.locator('[data-testid="tile-layer-create-btn"]').click();

    const tilesetLayersList = panel.locator(
      '[data-testid="tileset-layers-list"]',
    );
    await expect(tilesetLayersList).toBeVisible({ timeout: 30_000 });
    await expect(tilesetLayersList).toContainText(TILE_LAYER_NAME);
    await expect(tilesetLayersList).toContainText("tile");
    log98("tile-layer-created", { name: TILE_LAYER_NAME });

    await expect(
      panel.locator('[data-testid="tile-paint-cell-btn"]'),
    ).toBeEnabled({ timeout: 30_000 });
    const cellXInput = panel.locator('[data-testid="tile-cell-x"]');
    const cellYInput = panel.locator('[data-testid="tile-cell-y"]');
    await cellXInput.fill("2");
    await expect(cellXInput).toHaveValue("2");
    await cellYInput.fill("1");
    await expect(cellYInput).toHaveValue("1");
    await panel.locator('[data-testid="tile-paint-cell-btn"]').click();
    await expect(panel.locator('[data-testid="painted-cell-2-1"]')).toBeVisible(
      { timeout: 30_000 },
    );
    log98("cell-painted", { cell: "2,1" });
    // TASK-115: painting no longer force-saves in the panel (it
    // records in the asset log instead); save explicitly through the
    // enabled authoring Save button so the painted cell survives the
    // reload below ("1 tile" assertions).
    const saveBtn = page.locator('[data-testid="asset-save-btn"]');
    await expect(saveBtn).toBeEnabled({ timeout: 30_000 });
    await saveBtn.scrollIntoViewIfNeeded();
    await saveBtn.click();
    await expect(saveBtn).toBeDisabled({ timeout: 30_000 });

    // ── Reload + reopen (authoring doc prop refreshes on reload) ──
    await page.reload();
    await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
      timeout: WASM_LOAD_TIMEOUT,
    });
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    await page.waitForTimeout(1000);

    const fileMenu = await openMenu(page, "File");
    await fileMenu.locator('[data-testid="load-btn"]').click();
    await page.waitForTimeout(2000);

    await enterAuthoring(page);
    await toggleTilesetPanel(page);
    const row2 = page
      .locator('[data-testid^="asset-row-"]')
      .filter({ hasText: LEVEL_NAME });
    await expect(row2).toBeVisible({ timeout: 30_000 });
    await row2.locator('[data-testid="asset-open-btn"]').click();
    await expect(
      page.locator('[data-testid="asset-authoring-view"]'),
    ).toBeVisible({ timeout: 30_000 });
    await expect(page.locator('[data-testid="tab-layers"]')).toContainText(
      "Layers (1)",
      { timeout: 30_000 },
    );
    log98("level-reopened", { name: LEVEL_NAME });

    // Expected tileset id from the persisted document (read-only
    // bridge read) so the AC2 detail assertion compares real state.
    const expected = await page.evaluate(
      async (args: { layer: string }) => {
        const w = window as any;
        const doc = JSON.parse(await (w as any).__editorTest__.get_asset_document_json());
        const layer = (doc.layers ?? []).find(
          (l: any) => l.kind === "tile" && l.name === args.layer,
        );
        return { tilesetId: layer?.tileset_id ?? "" };
      },
      { layer: TILE_LAYER_NAME },
    );
    expect(expected.tilesetId).not.toBe("");

    // ── AC1: tile row with name and type in the Layers panel ──────
    await page.locator('[data-testid="tab-layers"]').click();
    const layersList = page.locator('[data-testid="layers-list"]');
    await expect(layersList).toBeVisible({ timeout: 30_000 });

    const tileRow = page
      .locator('[data-testid^="layer-row-"]')
      .filter({ hasText: TILE_LAYER_NAME });
    await expect(tileRow).toBeVisible({ timeout: 30_000 });
    await expect(tileRow.locator('[data-testid^="layer-kind-"]')).toHaveText(
      "tile",
    );
    await expect(
      tileRow.locator('[data-testid^="layer-count-"]'),
    ).toContainText("1 tile");
    log98("ac1-tile-row-visible", { name: TILE_LAYER_NAME, kind: "tile" });

    // ── AC2: click the row → real, honest read-only detail ────────
    await tileRow.click();
    await expect(page.locator('[data-testid="layer-detail-name"]')).toHaveText(
      TILE_LAYER_NAME,
    );
    await expect(page.locator('[data-testid="layer-detail-kind"]')).toHaveText(
      "tile",
    );
    await expect(
      page.locator('[data-testid="layer-detail-tileset"]'),
    ).toHaveText(expected.tilesetId);
    await expect(
      page.locator('[data-testid="layer-detail-count"]'),
    ).toContainText("1 tile");
    await expect(
      page.locator('[data-testid="layer-detail-readonly"]'),
    ).toBeVisible();
    await expect(
      page.locator('[data-testid="layer-detail-readonly"]'),
    ).toContainText("Tileset panel");
    // No inert control: tile rows offer no Delete button.
    await expect(tileRow.locator('[data-testid^="layer-delete-"]')).toHaveCount(
      0,
    );
    await expect(
      tileRow.locator('[data-testid^="layer-readonly-"]'),
    ).toBeVisible();
    log98("ac2-tile-detail-readonly", { tilesetId: expected.tilesetId });

    // ── AC3 regression: Scene Instance layer lifecycle intact ─────
    const sceneLayerNameInput = page.locator('[data-testid="layers-new-name"]');
    await sceneLayerNameInput.fill(SCENE_LAYER_NAME);
    await expect(sceneLayerNameInput).toHaveValue(SCENE_LAYER_NAME);
    await page
      .locator('[data-testid="layers-new-kind"]')
      .selectOption({ value: "actors" });
    await expect(sceneLayerNameInput).toHaveValue(SCENE_LAYER_NAME);
    await page.locator('[data-testid="layers-create-btn"]').click();

    const sceneRow = page
      .locator('[data-testid^="layer-row-"]')
      .filter({ hasText: SCENE_LAYER_NAME });
    await expect(sceneRow).toBeVisible({ timeout: 30_000 });
    await expect(sceneRow.locator('[data-testid^="layer-kind-"]')).toHaveText(
      "actors",
    );
    const sceneDelete = sceneRow.locator('[data-testid^="layer-delete-"]');
    await expect(sceneDelete).toHaveCount(1);

    await sceneRow.click();
    await expect(page.locator('[data-testid="layer-detail-kind"]')).toHaveText(
      "actors",
    );
    await expect(
      page.locator('[data-testid="layer-detail-count"]'),
    ).toContainText("0 instances");
    await expect(
      page.locator('[data-testid="layer-detail-readonly"]'),
    ).toHaveCount(0);
    log98("ac3-scene-row-created", { name: SCENE_LAYER_NAME });

    await sceneDelete.click();
    await expect(
      page
        .locator('[data-testid^="layer-row-"]')
        .filter({ hasText: SCENE_LAYER_NAME }),
    ).toHaveCount(0, { timeout: 30_000 });
    await expect(tileRow).toBeVisible();
    log98("ac3-scene-row-deleted", { name: SCENE_LAYER_NAME });

    // ── Read-only bridge cross-check of the list API ──────────────
    const check = await page.evaluate(
      async (args: { layer: string }) => {
        const w = window as any;
        const docJson = await (w as any).__editorTest__.get_asset_document_json();
        const doc = JSON.parse(docJson);
        const listedRaw = await (w as any).__editorTest__.list_scene_instance_layers_wasm(docJson);
        const listed =
          typeof listedRaw === "string" ? JSON.parse(listedRaw) : listedRaw;
        const entry = (Array.isArray(listed) ? listed : []).find(
          (l: any) => l.name === args.layer,
        );
        const docLayer = (doc.layers ?? []).find(
          (l: any) => l.kind === "tile" && l.name === args.layer,
        );
        return {
          entryKind: entry?.kind ?? "",
          entryTilesetId: entry?.tileset_id ?? "",
          entryTileCount: entry?.tile_count ?? -1,
          docTilesetId: docLayer?.tileset_id ?? "",
          listedCount: Array.isArray(listed) ? listed.length : -1,
        };
      },
      { layer: TILE_LAYER_NAME },
    );
    expect(check.entryKind).toBe("tile");
    expect(check.entryTileCount).toBe(1);
    expect(check.entryTilesetId).toBe(check.docTilesetId);
    expect(check.entryTilesetId).toBe(expected.tilesetId);
    log98("bridge-cross-check", check);
  });
});
