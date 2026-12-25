import { test, expect, type Page, type Locator } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task116-tile-canvas (TASK-116) — painting by clicking the TileCanvas
 * works while the tileset image is not decoded.
 *
 * Limitation 5 of TASK-96: TileCanvas sized the canvas only when the
 * tileset image finished loading (`if (!canvas || !image) return`), so
 * with an `image_ref` that never decodes (a freshly created tileset
 * pointing at a path that does not load) the canvas kept the browser
 * default 300x150 and a click could not reach cells past that box —
 * the deterministic route was the panel cell controls (task96 spec).
 *
 * This spec drives the REAL journey only, by UI clicks/fills (task96
 * journey shortened to the canvas step, tileset image_ref pointing at
 * a path that never decodes):
 *  1. Enter asset-authoring through the Tools menu and toggle the
 *     Tileset Panel on.
 *  2. Create a tileset through the panel form with a non-loading
 *     image_ref, a level asset through the ProjectAssetBrowser
 *     dialogs, and a tile layer through the panel form.
 *  3. AC1: the canvas is dimensioned from the grid geometry
 *     (50x50 cells of 16px = 800x800) despite no decoded image, and a
 *     canvas click at cell (12,10) paints that cell — observable in
 *     the panel painted-cells list. Cell (12,10) centre is
 *     (200,168) px, outside the old 300x150 default box.
 *  4. Save explicitly through the authoring Save button (TASK-115
 *     dirty route), reload, reopen the level through the browser and
 *     verify the canvas-painted cell survived, cross-checked with a
 *     read-only bridge read.
 *
 * Config: playwright.task116.config.ts (port 5284).
 */

const WASM_LOAD_TIMEOUT = 120_000;
const IMAGE_REF = "assets/tilesets/t116-never-decodes.png";
const TILESET_NAME = "t116-grass";
const LEVEL_NAME = "t116-level";
const LAYER_NAME = "Ground";
const TILE_PX = 16;
const GRID_CELLS = 50;
const TARGET = { x: 12, y: 10 };

function log116(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK116[${name}] ` + JSON.stringify(data));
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
        const landed = await confirm
          .click({ timeout: 2_000 })
          .then(() => true)
          .catch(() => false);
        if (landed) submitted = true;
        return false;
      },
      // 180s: the create round-trip through the local dev WASM
      // (unoptimized) exceeded the 60s TASK-121 calibration twice
      // in this worktree while task96 passes isolated in CI. The
      // predicate still requires the real dialog title change.
      { timeout: 180_000 },
    )
    .toBe(true);
}

/** Open a top-level menu by its trigger and return the dropdown. */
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
  await submitPromptStep(page, "Scene Asset Role", "level");

  const row = page
    .locator('[data-testid^="asset-row-"]')
    .filter({ hasText: LEVEL_NAME });
  await expect(row).toBeVisible({ timeout: 30_000 });
  return row;
}

/** The single paint canvas of the panel (testid added by the fix). */
function tileCanvas(panel: Locator): Locator {
  return panel.locator('[data-testid="tile-canvas"], canvas');
}

test.describe("TASK-116 tile canvas click painting", () => {
  test("AC1: canvas click paints and persists with tileset image never decoded", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    await boot(page);

    await enterAuthoring(page);
    const panel = await toggleTilesetPanel(page);
    await expect(panel).toContainText("Tilesets");
    log116("authoring-panel-mounted", {});

    // Tileset through the panel form (task75 pattern); the image_ref
    // path does not exist, so the image never decodes/loads.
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
    log116("tileset-created", { name: TILESET_NAME, imageRef: IMAGE_REF });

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
    log116("level-opened", { name: LEVEL_NAME });

    // Tile layer through the panel form, tileset assigned.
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
    log116("tile-layer-created", { name: LAYER_NAME });

    // ── AC1: canvas dimensioned from grid geometry, no decoded image ──
    const canvas = tileCanvas(panel);
    await expect(canvas).toHaveCount(1);
    await canvas.scrollIntoViewIfNeeded();
    await expect(canvas).toBeVisible({ timeout: 30_000 });

    // The canvas must be sized from the grid (50*16=800), not from a
    // decoded image and not the 300x150 browser default. (Pre-fix
    // evidence: width/height stayed 300/150 and a click at cell
    // (12,10) could not even land inside the element.)
    await expect
      .poll(
        async () =>
          canvas.evaluate((el: HTMLCanvasElement) => el.width),
        { timeout: 30_000 },
      )
      .toBe(GRID_CELLS * TILE_PX);
    await expect
      .poll(
        async () =>
          canvas.evaluate((el: HTMLCanvasElement) => el.height),
        { timeout: 30_000 },
      )
      .toBe(GRID_CELLS * TILE_PX);

    // Click the centre of cell (12,10) as a user sees it: the panel
    // CSS renders the 800px canvas scaled down, so the click point
    // is the cell-centre fraction of the rendered box — exactly the
    // mapping TileCanvas must honour (pre-fix it divided raw client
    // offsets by the tile size, ignoring any CSS scaling).
    const box = await canvas.boundingBox();
    expect(box).not.toBeNull();
    const clickLanded = await canvas
      .click({
        position: {
          x: box!.width * ((TARGET.x + 0.5) / GRID_CELLS),
          y: box!.height * ((TARGET.y + 0.5) / GRID_CELLS),
        },
        timeout: 10_000,
      })
      .then(() => true)
      .catch(() => false);
    log116("canvas-click-attempt", {
      clickLanded,
      renderedWidth: Math.round(box!.width),
      renderedHeight: Math.round(box!.height),
      canvasWidth: GRID_CELLS * TILE_PX,
    });

    // The click painted the target cell (observable in the panel list).
    await expect(
      panel.locator(`[data-testid="painted-cell-${TARGET.x}-${TARGET.y}"]`),
    ).toBeVisible({ timeout: 30_000 });
    log116("canvas-painted", { cell: `${TARGET.x},${TARGET.y}` });

    // ── Persistence: explicit save (TASK-115 dirty route), reload ──
    const saveBtn = page.locator('[data-testid="asset-save-btn"]');
    await expect(saveBtn).toBeEnabled({ timeout: 30_000 });
    await saveBtn.scrollIntoViewIfNeeded();
    await expect(saveBtn).toBeEnabled({ timeout: 30_000 });
    await saveBtn.click();
    await expect(saveBtn).toBeDisabled({ timeout: 30_000 });
    log116("saved-explicitly", {});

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
      panel2.locator(`[data-testid="painted-cell-${TARGET.x}-${TARGET.y}"]`),
    ).toBeVisible({ timeout: 30_000 });
    log116("persisted-after-reload", {
      cell: `${TARGET.x},${TARGET.y}`,
    });

    // Read-only bridge cross-check: the persisted document body holds
    // the canvas-painted cell on the GUI-created tile layer.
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
        return { layerFound: !!layer, cells: normalized };
      },
      { layer: LAYER_NAME },
    );
    expect(check.layerFound).toBe(true);
    expect(check.cells).toContain(`${TARGET.x},${TARGET.y}`);
    log116("bridge-cross-check", check);
  });
});
