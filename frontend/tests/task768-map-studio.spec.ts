import { test, expect, type Page, type Locator } from "@playwright/test";
import { deflateSync } from "node:zlib";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task768-map-studio (TASK-768) — paint and reopen a texturised level
 * with the full-window Map studio.
 *
 * Journey (real UI controls, real OPFS assets, real WASM bridge):
 *  1. Import a real asymmetric PNG sheet (32x16, two 16x16 tiles:
 *     tile 0 = red/green/blue/yellow quadrants, tile 1 = cyan) through
 *     the AssetNavigator import input (task65 pattern).
 *  2. Enter asset-authoring (Tools > Project Asset Browser) and toggle
 *     the Tileset Panel; create the tileset pointing at the imported
 *     sheet (columns 2) and a level asset through the browser dialogs.
 *  3. Create a pre-existing IntGrid layer ("Imported Meta") and a tile
 *     layer ("Ground", routed through asset.create_tile_layer).
 *  4. Open the full-window Map studio from the level header
 *     (`open-map-studio-btn`): header shows the asset reference,
 *     Undo/Redo/Save and Back to asset; the studio panel exposes the
 *     tileset/layer/tile selection summary and cell coordinates.
 *  5. Fit, paint cell (0,0) with tile 0 and (1,0) with tile 1 by
 *     clicking the canvas; verify the rendered pixels carry the real
 *     asymmetric texture (quadrants + cyan), the #333333 grid border
 *     and the #111111 outer frame; change zoom, switch to Erase and
 *     erase (1,0) by clicking the canvas.
 *  6. Paint (2,0), Undo it (cell disappears + canvas pixel reverts),
 *     Redo it (reappears), Save through the studio header and return
 *     to the asset ("Back to asset").
 *  7. Spy assertions: create_tile_layer / paint_tile / erase_tile all
 *     receive the SAME asset reference (the level logical path) and
 *     the created layer id.
 *  8. Reload, File > Load Project, reopen the level, open the Map
 *     studio again: painted cells, tile indices, layer and texture
 *     pixels match the persisted document; the pre-existing layer
 *     survived (AC3).
 *
 * Second test: a tileset whose image_ref has no OPFS resource shows
 * the explicit diagnostic (distinguishable from tile 0) while tile 0
 * still paints a marker cell (fallback orange, never tile-0 pixels).
 *
 * Config: playwright.task768.config.ts (port 53768).
 */

const WASM_LOAD_TIMEOUT = 120_000;
const SHEET_NAME = "t768-sheet.png";
const TILESET_NAME = "t768-sheet";
const LEVEL_NAME = "t768-level";
const LAYER_NAME = "Ground";
const IMPORTED_LAYER = "Imported Meta";
const GRID_CELLS = 50;
const TILE_PX = 16;
const MISSING_IMAGE_REF = "assets/tilesets/t768-missing.png";
const MISSING_TILESET = "t768-missing";
const MISSING_LEVEL = "t768-missing-level";

const GRID_RGB = [51, 51, 51]; // #333333
const OUTER_RGB = [17, 17, 17]; // #111111
const FALLBACK_RGB = [232, 163, 61]; // #e8a33d
const TILE0_QUADRANTS = {
  red: [255, 0, 0],
  green: [0, 255, 0],
  blue: [0, 0, 255],
  yellow: [255, 255, 0],
};
const TILE1_CYAN = [0, 255, 255];

const T0 = Date.now();
function log768(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(
    `TASK768[${((Date.now() - T0) / 1000).toFixed(1)}s:${name}] ` +
      JSON.stringify(data),
  );
}

const CRC_TABLE = (() => {
  const table = new Uint32Array(256);
  for (let n = 0; n < 256; n++) {
    let c = n;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    table[n] = c >>> 0;
  }
  return table;
})();

function crc32(buf: Buffer): number {
  let c = 0xffffffff;
  for (const b of buf) c = CRC_TABLE[(c ^ b) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}

function pngChunk(type: string, data: Buffer): Buffer {
  const len = Buffer.alloc(4);
  len.writeUInt32BE(data.length);
  const body = Buffer.concat([Buffer.from(type, "ascii"), data]);
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(body));
  return Buffer.concat([len, body, crc]);
}

/**
 * 32x16 RGBA PNG, two 16x16 tiles:
 *  - tile 0 (x 0..15): four asymmetric 8x8 quadrants
 *    (top-left red, top-right green, bottom-left blue, bottom-right yellow);
 *  - tile 1 (x 16..31): solid cyan (distinct from every tile-0 quadrant).
 */
function makeSheetPng(): Buffer {
  const W = 32;
  const H = 16;
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(W, 0);
  ihdr.writeUInt32BE(H, 4);
  ihdr[8] = 8;
  ihdr[9] = 6;
  const raw = Buffer.alloc(H * (1 + W * 4));
  for (let y = 0; y < H; y++) {
    const rowStart = y * (1 + W * 4);
    raw[rowStart] = 0;
    for (let x = 0; x < W; x++) {
      const i = rowStart + 1 + x * 4;
      if (x < TILE_PX) {
        const top = y < TILE_PX / 2;
        const left = x < TILE_PX / 2;
        if (top && left) {
          raw[i] = 255;
        } else if (top && !left) {
          raw[i + 1] = 255;
        } else if (!top && left) {
          raw[i + 2] = 255;
        } else {
          raw[i] = 255;
          raw[i + 1] = 255;
        }
      } else {
        raw[i + 1] = 255;
        raw[i + 2] = 255;
      }
      raw[i + 3] = 255;
    }
  }
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    pngChunk("IHDR", ihdr),
    pngChunk("IDAT", deflateSync(raw)),
    pngChunk("IEND", Buffer.alloc(0)),
  ]);
}

async function boot(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.waitForFunction(
    () => {
      const t = (window as any).__editorTest__;
      return (
        typeof t?.list_tilesets === "function" &&
        typeof t?.paint_tile === "function" &&
        typeof t?.erase_tile === "function" &&
        typeof t?.create_tile_layer === "function" &&
        typeof t?.create_scene_asset === "function" &&
        typeof t?.get_asset_document_json === "function" &&
        typeof t?.list_asset_files === "function"
      );
    },
    undefined,
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.waitForTimeout(1000);
}

/**
 * Patch the DEV bridge bindings through `__editorTest__` (its setters
 * write back into the internal registry the services call, engine-bridge
 * TASK-329) so the spec can assert the exact arguments each route used.
 */
async function installBridgeSpy(page: Page): Promise<void> {
  await page.evaluate(() => {
    const t = (window as any).__editorTest__;
    const calls: Record<string, unknown[][]> = {
      create_tile_layer: [],
      paint_tile: [],
      erase_tile: [],
    };
    (window as any).__task768Calls = calls;
    for (const name of Object.keys(calls)) {
      const orig = t[name];
      t[name] = (...args: unknown[]) => {
        calls[name].push(args);
        return orig(...args);
      };
    }
  });
}

async function readSpy(page: Page): Promise<Record<string, unknown[][]>> {
  return page.evaluate(() => (window as any).__task768Calls);
}

async function listAssetIds(page: Page): Promise<string[]> {
  return page.evaluate(async () => {
    const raw = await (window as any).__editorTest__.list_asset_files();
    const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
    const value = parsed?.value ?? parsed;
    return (Array.isArray(value) ? value : []).map((f: any) => f.id as string);
  });
}

async function activeTestId(page: Page): Promise<string | null> {
  return page.evaluate(
    () => document.activeElement?.getAttribute("data-testid") ?? null,
  );
}

async function expectActive(page: Page, testId: string): Promise<void> {
  await expect.poll(() => activeTestId(page)).toBe(testId);
}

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
      { timeout: 180_000 },
    )
    .toBe(true);
}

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

async function createLevelViaBrowser(
  page: Page,
  name: string,
): Promise<Locator> {
  const browser = page.locator('[data-testid="project-asset-browser"]');
  await browser.locator('[data-testid="create-asset-btn"]').click();
  const nameDialog = page.locator('[data-testid="prompt-dialog"]');
  await expect(nameDialog).toBeVisible({ timeout: 10_000 });
  await submitPromptStep(page, "Create Scene Asset", name);
  await submitPromptStep(page, "Scene Asset Role", "level");
  const row = page
    .locator('[data-testid^="asset-row-"]')
    .filter({ hasText: name });
  await expect(row).toBeVisible({ timeout: 30_000 });
  return row;
}

async function importSheetPng(page: Page): Promise<void> {
  const importBtn = page.locator('[data-testid="import-image-btn"]').first();
  const strip = page.getByRole("button", { name: "Open Assets dock" });
  await expect
    .poll(
      async () =>
        (await importBtn.isVisible().catch(() => false)) ||
        (await strip.isVisible().catch(() => false)),
      {
        timeout: 15_000,
        intervals: [300],
        message: "assets dock affordance rendered",
      },
    )
    .toBe(true);
  if (!(await importBtn.isVisible().catch(() => false))) {
    await strip.click();
  }
  await expect(importBtn).toBeVisible({ timeout: 15_000 });
  await page
    .locator('[data-testid="import-image-input"]')
    .first()
    .setInputFiles({
      name: SHEET_NAME,
      mimeType: "image/png",
      buffer: makeSheetPng(),
    });
  const status = page.locator('[data-testid="import-image-status"]').first();
  await expect(status).toBeVisible({ timeout: 15_000 });
  await expect(status).toContainText(SHEET_NAME);
  await expect
    .poll(async () => (await listAssetIds(page)).includes(SHEET_NAME), {
      timeout: 15_000,
      message: "imported sheet appears in list_asset_files",
    })
    .toBe(true);
  await expect(page.locator('[data-testid="import-image-error"]')).toHaveCount(
    0,
  );
}

async function createTilesetViaPanel(
  panel: Locator,
  name: string,
  imageRef: string,
  columns: number,
): Promise<void> {
  await panel.getByRole("button", { name: /New Tileset/ }).click();
  const nameInput = panel.getByPlaceholder("Name", { exact: true });
  await nameInput.fill(name);
  await expect(nameInput).toHaveValue(name);
  const imageInput = panel.getByPlaceholder(/Image path/);
  await imageInput.fill(imageRef);
  await expect(imageInput).toHaveValue(imageRef);
  const colsInput = panel.getByPlaceholder("Columns");
  await colsInput.fill(String(columns));
  await expect(colsInput).toHaveValue(String(columns));
  await panel.getByRole("button", { name: "Create", exact: true }).click();
  await expect(
    panel.locator("ul li").filter({ hasText: name }).first(),
  ).toBeVisible({ timeout: 30_000 });
}

async function createLayerViaPanel(
  panel: Locator,
  name: string,
  kind: "tile" | "int_grid",
  tilesetName?: string,
): Promise<void> {
  const nameInput = panel.locator('[data-testid="tile-layer-name"]');
  await nameInput.fill(name);
  await expect(nameInput).toHaveValue(name);
  await panel.locator('[data-testid="tile-layer-kind"]').selectOption(kind);
  if (kind === "tile") {
    await expect(nameInput).toHaveValue(name);
    if (tilesetName) {
      await panel
        .locator('[data-testid="tile-layer-tileset"]')
        .selectOption({ label: tilesetName });
    }
    await expect(nameInput).toHaveValue(name);
  }
  await panel.locator('[data-testid="tile-layer-create-btn"]').click();
  const layersList = panel.locator('[data-testid="tileset-layers-list"]');
  await expect(layersList).toBeVisible({ timeout: 30_000 });
  await expect(layersList).toContainText(name, { timeout: 30_000 });
}

async function selectTilesetAndLayer(
  panel: Locator,
  tilesetName: string,
  layerName: string,
): Promise<void> {
  const tsItem = panel
    .locator("ul li")
    .filter({ hasText: tilesetName })
    .first();
  await expect(tsItem).toBeVisible({ timeout: 30_000 });
  await tsItem.click();
  const layerRow = panel
    .locator('[data-testid^="tileset-layer-row-"]')
    .filter({ hasText: layerName })
    .first();
  await expect(layerRow).toBeVisible({ timeout: 30_000 });
  await layerRow.click();
}

async function openMapStudio(page: Page): Promise<Locator> {
  const btn = page.locator('[data-testid="open-map-studio-btn"]');
  await expect(btn).toBeVisible({ timeout: 30_000 });
  await btn.click();
  const studio = page.locator('[data-testid="map-studio-panel"]');
  await expect(studio).toBeVisible({ timeout: 30_000 });
  return studio;
}

function cellCenter(
  box: { width: number; height: number },
  cx: number,
  cy: number,
): { x: number; y: number } {
  return {
    x: (box.width * (cx + 0.5)) / GRID_CELLS,
    y: (box.height * (cy + 0.5)) / GRID_CELLS,
  };
}

async function clickCell(
  canvas: Locator,
  cx: number,
  cy: number,
): Promise<void> {
  const box = await canvas.boundingBox();
  expect(box, "tile canvas rendered with a bounding box").not.toBeNull();
  await canvas.click({ position: cellCenter(box!, cx, cy) });
}

async function hoverCell(
  canvas: Locator,
  cx: number,
  cy: number,
): Promise<void> {
  const box = await canvas.boundingBox();
  expect(box, "tile canvas rendered with a bounding box").not.toBeNull();
  await canvas.hover({ position: cellCenter(box!, cx, cy) });
}

async function samplePixel(
  canvas: Locator,
  x: number,
  y: number,
): Promise<number[]> {
  return canvas.evaluate(
    (el, p) => {
      const c = el as HTMLCanvasElement;
      const ctx = c.getContext("2d");
      if (!ctx) return [-1, -1, -1, -1];
      const d = ctx.getImageData(p.x, p.y, 1, 1).data;
      return [d[0], d[1], d[2], d[3]];
    },
    { x, y },
  );
}

function rgbEquals(actual: number[], expected: number[]): boolean {
  return (
    actual[0] === expected[0] &&
    actual[1] === expected[1] &&
    actual[2] === expected[2] &&
    actual[3] === 255
  );
}

interface LayerSummary {
  id: string;
  name: string;
  kind: string;
  tileset_id: string;
}

async function readDocSummary(page: Page): Promise<{
  logicalPath: string;
  layers: LayerSummary[];
  groundCells: Record<string, number>;
}> {
  return page.evaluate(async () => {
    const t = (window as any).__editorTest__;
    const doc = JSON.parse(await t.get_asset_document_json());
    const layers = (doc.layers ?? []) as any[];
    const ground = layers.find(
      (l: any) => l.kind === "tile" && l.name === "Ground",
    );
    const cells: Record<string, number> = {};
    for (const [key, ref] of Object.entries((ground?.grid ?? {}) as any)) {
      const nums = key.match(/-?\d+/g) ?? [];
      if (nums.length >= 2) {
        cells[`${nums[0]},${nums[1]}`] = (ref as any).local_index;
      }
    }
    return {
      logicalPath: doc.logical_path as string,
      layers: layers.map((l: any) => ({
        id: l.id as string,
        name: l.name as string,
        kind: l.kind as string,
        tileset_id: (l.tileset_id ?? "") as string,
      })),
      groundCells: cells,
    };
  });
}

test.describe("TASK-768 map studio textured level painting", () => {
  test("AC1+AC2+AC3: paint with Fit, erase after zoom, undo, save and reopen textured level", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    await boot(page);
    await installBridgeSpy(page);

    // ── Real asymmetric sheet imported through the Assets dock ──
    await importSheetPng(page);
    log768("sheet-imported", { name: SHEET_NAME });

    // ── Authoring + tileset + level through the real GUI routes ──
    await enterAuthoring(page);
    const dockPanel = await toggleTilesetPanel(page);
    await createTilesetViaPanel(dockPanel, TILESET_NAME, SHEET_NAME, 2);
    log768("tileset-created", { name: TILESET_NAME, imageRef: SHEET_NAME });

    const levelRow = await createLevelViaBrowser(page, LEVEL_NAME);
    await levelRow.locator('[data-testid="asset-open-btn"]').click();
    await expect(
      page.locator('[data-testid="asset-authoring-view"]'),
    ).toBeVisible({ timeout: 30_000 });
    await expect(page.locator('[data-testid="tab-layers"]')).toBeVisible({
      timeout: 30_000,
    });
    log768("level-opened", { name: LEVEL_NAME });

    // Pre-existing (imported-like) IntGrid layer + tile layer.
    await dockPanel.scrollIntoViewIfNeeded();
    await createLayerViaPanel(dockPanel, IMPORTED_LAYER, "int_grid");
    await createLayerViaPanel(dockPanel, LAYER_NAME, "tile", TILESET_NAME);
    log768("layers-created", { imported: IMPORTED_LAYER, tile: LAYER_NAME });

    // ── AC1: full-window Map studio ──
    const studio = await openMapStudio(page);
    await expect(
      studio.locator('[data-testid="map-studio-level-ref"]'),
    ).toContainText(LEVEL_NAME);
    await expect(
      studio.locator('[data-testid="map-studio-back"]'),
    ).toBeVisible();

    const panel = studio.locator('[data-testid="tileset-panel"]');
    const layersList = panel.locator('[data-testid="tileset-layers-list"]');
    await expect(layersList).toBeVisible({ timeout: 30_000 });
    await expect(layersList).toContainText(IMPORTED_LAYER);
    await expect(layersList).toContainText(LAYER_NAME);

    await selectTilesetAndLayer(panel, TILESET_NAME, LAYER_NAME);
    await expect(
      panel.locator('[data-testid="tileset-selected-name"]'),
    ).toHaveText(TILESET_NAME);
    await expect(
      panel.locator('[data-testid="tileset-selected-layer"]'),
    ).toHaveText(LAYER_NAME);
    await expect(
      panel.locator('[data-testid="tileset-selected-tile"]'),
    ).toHaveText("#0");

    const viewport = panel.locator('[data-testid="tile-canvas-viewport"]');
    await expect
      .poll(async () => viewport.getAttribute("data-image-state"), {
        timeout: 30_000,
        message: "tileset sheet decoded from OPFS resources/",
      })
      .toBe("ready");
    const canvas = panel.locator('[data-testid="tile-canvas"]');
    await expect(canvas).toHaveCount(1);
    await expect(canvas).toBeVisible({ timeout: 30_000 });
    log768("studio-open", { imageState: "ready" });

    // Fit + hover coordinates + paint cell (0,0) with tile 0.
    await panel.locator('[data-testid="tile-canvas-zoom-fit"]').click();
    const zoomLabel = panel.locator('[data-testid="tile-canvas-zoom-label"]');
    const zoomBefore = (await zoomLabel.textContent()) ?? "";
    expect(zoomBefore).toMatch(/%$/);

    await hoverCell(canvas, 0, 0);
    await expect(
      panel.locator('[data-testid="tile-coordinates"]'),
    ).toContainText("X 0 · Y 0");
    await clickCell(canvas, 0, 0);
    await expect(panel.locator('[data-testid="painted-cell-0-0"]')).toBeVisible(
      { timeout: 30_000 },
    );

    // Real asymmetric texture: tile 0 quadrants, crisp grid border and
    // outer frame (pixel coordinates are backing-store coordinates).
    expect(
      rgbEquals(await samplePixel(canvas, 4, 4), TILE0_QUADRANTS.red),
    ).toBe(true);
    expect(
      rgbEquals(await samplePixel(canvas, 12, 4), TILE0_QUADRANTS.green),
    ).toBe(true);
    expect(
      rgbEquals(await samplePixel(canvas, 4, 12), TILE0_QUADRANTS.blue),
    ).toBe(true);
    expect(
      rgbEquals(await samplePixel(canvas, 12, 12), TILE0_QUADRANTS.yellow),
    ).toBe(true);
    expect(rgbEquals(await samplePixel(canvas, TILE_PX, 8), GRID_RGB)).toBe(
      true,
    );
    expect(rgbEquals(await samplePixel(canvas, 0, 8), OUTER_RGB)).toBe(true);
    log768("texture-verified", { cell: "0,0", tile: 0 });

    // Paint cell (1,0) with tile 1 (cyan) — distinct sheet cell.
    const tileInput = panel.locator('[data-testid="tile-index-input"]');
    await tileInput.fill("1");
    await expect(tileInput).toHaveValue("1");
    await expect(
      panel.locator('[data-testid="tileset-selected-tile"]'),
    ).toHaveText("#1");
    await clickCell(canvas, 1, 0);
    await expect(panel.locator('[data-testid="painted-cell-1-0"]')).toBeVisible(
      { timeout: 30_000 },
    );
    expect(
      rgbEquals(await samplePixel(canvas, TILE_PX + 4, 4), TILE1_CYAN),
    ).toBe(true);

    // Change zoom, then erase cell (1,0) by clicking the canvas.
    await panel.locator('[data-testid="tile-canvas-zoom-out"]').click();
    await expect
      .poll(async () => (await zoomLabel.textContent()) ?? "")
      .not.toBe(zoomBefore);
    await panel.locator('[data-testid="tile-mode-erase"]').click();
    await clickCell(canvas, 1, 0);
    await expect(panel.locator('[data-testid="painted-cell-1-0"]')).toHaveCount(
      0,
      { timeout: 30_000 },
    );
    await expect(
      panel.locator('[data-testid="painted-cell-0-0"]'),
    ).toBeVisible();
    log768("erase-after-zoom", {
      zoomBefore,
      zoomAfter: await zoomLabel.textContent(),
    });

    // Paint (2,0) with tile 0 again, then Undo/Redo from the studio.
    await panel.locator('[data-testid="tile-mode-paint"]').click();
    await tileInput.fill("0");
    await expect(tileInput).toHaveValue("0");
    await clickCell(canvas, 2, 0);
    await expect(panel.locator('[data-testid="painted-cell-2-0"]')).toBeVisible(
      { timeout: 30_000 },
    );
    expect(
      rgbEquals(
        await samplePixel(canvas, 2 * TILE_PX + 4, 4),
        TILE0_QUADRANTS.red,
      ),
    ).toBe(true);

    const undoBtn = studio.locator('[data-testid="map-studio-undo"]');
    await expect(undoBtn).toBeEnabled({ timeout: 30_000 });
    await undoBtn.click();
    await expect(panel.locator('[data-testid="painted-cell-2-0"]')).toHaveCount(
      0,
      { timeout: 30_000 },
    );
    // Undo redraws the canvas: the cell returns to the empty grid.
    expect((await samplePixel(canvas, 2 * TILE_PX + 4, 4))[3]).toBe(0);
    const redoBtn = studio.locator('[data-testid="map-studio-redo"]');
    await expect(redoBtn).toBeEnabled({ timeout: 30_000 });
    await redoBtn.click();
    await expect(panel.locator('[data-testid="painted-cell-2-0"]')).toBeVisible(
      { timeout: 30_000 },
    );
    expect(
      rgbEquals(
        await samplePixel(canvas, 2 * TILE_PX + 4, 4),
        TILE0_QUADRANTS.red,
      ),
    ).toBe(true);
    log768("undo-redo", { cell: "2,0" });

    // Save from the studio header, then return to the asset.
    const dirtyBadge = studio.locator('[data-testid="map-studio-dirty"]');
    await expect(dirtyBadge).toHaveAttribute("data-dirty", "true", {
      timeout: 30_000,
    });
    const saveBtn = studio.locator('[data-testid="map-studio-save"]');
    await expect(saveBtn).toBeEnabled({ timeout: 30_000 });
    await saveBtn.click();
    await expect(dirtyBadge).toHaveAttribute("data-dirty", "false", {
      timeout: 30_000,
    });
    await expect(saveBtn).toBeDisabled({ timeout: 30_000 });
    log768("saved", {});

    await studio.locator('[data-testid="map-studio-back"]').click();
    await expect(page.locator('[data-testid="map-studio-panel"]')).toHaveCount(
      0,
      { timeout: 30_000 },
    );
    await expect(
      page.locator('[data-testid="asset-authoring-view"]'),
    ).toBeVisible();
    await expect(
      page.locator('[data-testid="authoring-asset-name"]'),
    ).toContainText(LEVEL_NAME);
    log768("back-to-asset", {});

    // ── AC2: same asset reference across create/paint/erase ──
    const docBeforeReload = await readDocSummary(page);
    const groundLayer = docBeforeReload.layers.find(
      (l) => l.kind === "tile" && l.name === LAYER_NAME,
    );
    expect(
      groundLayer,
      "Ground layer present in persisted document",
    ).toBeTruthy();
    expect(groundLayer!.tileset_id).not.toBe("");
    const spy = await readSpy(page);
    expect(spy.create_tile_layer).toHaveLength(1);
    expect(spy.create_tile_layer[0][0]).toBe(docBeforeReload.logicalPath);
    expect(spy.create_tile_layer[0][1]).toBe(groundLayer!.id);
    expect(spy.create_tile_layer[0][2]).toBe(LAYER_NAME);
    expect(spy.create_tile_layer[0][3]).toBe(groundLayer!.tileset_id);
    expect(spy.create_tile_layer[0][4]).toBe(GRID_CELLS);
    expect(spy.create_tile_layer[0][5]).toBe(GRID_CELLS);
    for (const call of [...spy.paint_tile, ...spy.erase_tile]) {
      expect(call[0]).toBe(docBeforeReload.logicalPath);
      expect(call[1]).toBe(groundLayer!.id);
    }
    const paintCells = spy.paint_tile.map((c) => `${c[2]},${c[3]}:${c[5]}`);
    expect(paintCells).toContain("0,0:0");
    expect(paintCells).toContain("1,0:1");
    expect(paintCells).toContain("2,0:0");
    const eraseCells = spy.erase_tile.map((c) => `${c[2]},${c[3]}`);
    expect(eraseCells).toContain("1,0");
    for (const call of spy.paint_tile) {
      expect(call[4]).toBe(groundLayer!.tileset_id);
    }
    log768("spy-verified", {
      assetRef: docBeforeReload.logicalPath,
      layerId: groundLayer!.id,
      paintCalls: spy.paint_tile.length,
      eraseCalls: spy.erase_tile.length,
    });

    expect(docBeforeReload.groundCells).toEqual({ "0,0": 0, "2,0": 0 });

    // ── AC2/AC3: reload, Load Project, reopen level and Map studio ──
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
    const row2 = page
      .locator('[data-testid^="asset-row-"]')
      .filter({ hasText: LEVEL_NAME });
    await expect(row2).toBeVisible({ timeout: 30_000 });
    await row2.locator('[data-testid="asset-open-btn"]').click();
    await expect(
      page.locator('[data-testid="asset-authoring-view"]'),
    ).toBeVisible({ timeout: 30_000 });

    const studio2 = await openMapStudio(page);
    const panel2 = studio2.locator('[data-testid="tileset-panel"]');
    const layersList2 = panel2.locator('[data-testid="tileset-layers-list"]');
    await expect(layersList2).toBeVisible({ timeout: 30_000 });
    // AC3: the pre-existing IntGrid layer survived layer creation/painting.
    await expect(layersList2).toContainText(IMPORTED_LAYER);
    await expect(layersList2).toContainText(LAYER_NAME);

    await selectTilesetAndLayer(panel2, TILESET_NAME, LAYER_NAME);
    await expect(
      panel2.locator('[data-testid="painted-cell-0-0"]'),
    ).toBeVisible({ timeout: 30_000 });
    await expect(
      panel2.locator('[data-testid="painted-cell-2-0"]'),
    ).toBeVisible({ timeout: 30_000 });
    await expect(
      panel2.locator('[data-testid="painted-cell-1-0"]'),
    ).toHaveCount(0);
    await expect(
      panel2.locator('[data-testid="painted-cell-0-0"]'),
    ).toContainText("tile #0");
    await expect(
      panel2.locator('[data-testid="painted-cell-2-0"]'),
    ).toContainText("tile #0");

    const viewport2 = panel2.locator('[data-testid="tile-canvas-viewport"]');
    await expect
      .poll(async () => viewport2.getAttribute("data-image-state"), {
        timeout: 30_000,
        message: "texture resolves again from OPFS after reload",
      })
      .toBe("ready");
    const canvas2 = panel2.locator('[data-testid="tile-canvas"]');
    await canvas2.evaluate((el: HTMLCanvasElement) => el.width);
    expect(
      rgbEquals(await samplePixel(canvas2, 4, 4), TILE0_QUADRANTS.red),
    ).toBe(true);
    expect(
      rgbEquals(await samplePixel(canvas2, 12, 12), TILE0_QUADRANTS.yellow),
    ).toBe(true);

    // Visual painted cells match the persisted document exactly.
    const docAfterReload = await readDocSummary(page);
    expect(docAfterReload.logicalPath).toBe(docBeforeReload.logicalPath);
    const groundAfter = docAfterReload.layers.find(
      (l) => l.kind === "tile" && l.name === LAYER_NAME,
    );
    expect(groundAfter, "Ground layer persisted").toBeTruthy();
    expect(groundAfter!.id).toBe(groundLayer!.id);
    expect(groundAfter!.tileset_id).toBe(groundLayer!.tileset_id);
    expect(docAfterReload.groundCells).toEqual({ "0,0": 0, "2,0": 0 });
    const importedAfter = docAfterReload.layers.find(
      (l) => l.kind === "int_grid" && l.name === IMPORTED_LAYER,
    );
    expect(importedAfter, "pre-existing layer preserved").toBeTruthy();

    await studio2.locator('[data-testid="map-studio-back"]').click();
    await expect(page.locator('[data-testid="map-studio-panel"]')).toHaveCount(
      0,
      { timeout: 30_000 },
    );
    await expect(
      page.locator('[data-testid="asset-authoring-view"]'),
    ).toBeVisible();
    log768("reopened-verified", {
      cells: docAfterReload.groundCells,
      layers: docAfterReload.layers.map((l) => l.name),
    });
  });

  test("AC3: missing tileset image shows a diagnostic distinct from tile 0 while tile 0 still paints", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    await boot(page);

    await enterAuthoring(page);
    const dockPanel = await toggleTilesetPanel(page);
    await createTilesetViaPanel(
      dockPanel,
      MISSING_TILESET,
      MISSING_IMAGE_REF,
      16,
    );

    const levelRow = await createLevelViaBrowser(page, MISSING_LEVEL);
    await levelRow.locator('[data-testid="asset-open-btn"]').click();
    await expect(
      page.locator('[data-testid="asset-authoring-view"]'),
    ).toBeVisible({ timeout: 30_000 });
    await expect(page.locator('[data-testid="tab-layers"]')).toBeVisible({
      timeout: 30_000,
    });

    await dockPanel.scrollIntoViewIfNeeded();
    await createLayerViaPanel(dockPanel, LAYER_NAME, "tile", MISSING_TILESET);

    const studio = await openMapStudio(page);
    const panel = studio.locator('[data-testid="tileset-panel"]');
    await selectTilesetAndLayer(panel, MISSING_TILESET, LAYER_NAME);

    const viewport = panel.locator('[data-testid="tile-canvas-viewport"]');
    await expect
      .poll(async () => viewport.getAttribute("data-image-state"), {
        timeout: 30_000,
        message: "missing image reported as missing (not silently tile 0)",
      })
      .toBe("missing");

    const diagnostic = panel.locator(
      '[data-testid="tile-canvas-image-diagnostic"]',
    );
    await expect(diagnostic).toBeVisible({ timeout: 30_000 });
    await expect(diagnostic).toContainText(MISSING_IMAGE_REF);
    await expect(diagnostic).toContainText("not found");
    await expect(diagnostic).toContainText("not tile 0");
    log768("missing-diagnostic", {
      text: ((await diagnostic.textContent()) ?? "").trim(),
    });

    // Tile 0 still paints: the fallback marker is never tile-0 pixels.
    const canvas = panel.locator('[data-testid="tile-canvas"]');
    await expect(canvas).toBeVisible({ timeout: 30_000 });
    await clickCell(canvas, 0, 0);
    await expect(panel.locator('[data-testid="painted-cell-0-0"]')).toBeVisible(
      { timeout: 30_000 },
    );
    const markerCorner = await samplePixel(canvas, 2, 2);
    expect(rgbEquals(markerCorner, FALLBACK_RGB)).toBe(true);
    // Contrast with the real-texture fixture: no tile-0 quadrant colour
    // and no real sheet pixel can be mistaken for the fallback marker.
    for (const quadrant of Object.values(TILE0_QUADRANTS)) {
      expect(rgbEquals(markerCorner, quadrant)).toBe(false);
    }
    log768("fallback-marker", { pixel: markerCorner });

    await studio.locator('[data-testid="map-studio-back"]').click();
    await expect(page.locator('[data-testid="map-studio-panel"]')).toHaveCount(
      0,
      { timeout: 30_000 },
    );
  });
});
