import { test, expect, type Page, type Locator } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * TASK-769 — terrain-rule preview (AC1 focal browser witness).
 *
 * Seeds a level whose manual source layer holds a T shape on a 5x3 grid
 * ((0,0) (1,0) (2,0) (1,1), generation 4) and one AutoLayer with a single
 * "top neighbours empty" 3x3 rule emitting tile 7. The Rust preview must
 * therefore affect exactly (0,0), (1,0) and (2,0) — the top row fires
 * because out-of-bounds neighbours read as empty (border case); (1,1)
 * does not. Entry/seed helpers mirror auto-layer.spec.ts (task105/TASK-80
 * pattern): bridge-seeded level, Project Asset Browser route, Tools menu
 * Auto Layer Panel toggle.
 *
 * Journey: Preview → toggle Input/Result in the same framing with only
 * the affected cells highlighted → Cancel (nothing written) → Preview →
 * Apply (cached becomes the previewed cells, manual layer untouched) →
 * Preview again reports 0 affected (idempotent).
 *
 * AC2/AC3 depth (Rust==GUI parity, revision conflict, undo after reopen)
 * is pinned by the Rust focal suites (editor-model auto_layer unit tests
 * and editor-bevy auto_layer_preview integration tests); this spec is the
 * AC1 browser surface.
 */

const WASM_LOAD_TIMEOUT = 120_000;
const ASSET_NAME = "task769-level";
const AUTO_LAYER_ID = "task769-auto";
const SOURCE_LAYER_ID = "task769-src";
const TILESET_ID = "task769-ts";
const AUTO_LAYER_NAME = "Task769 Auto";

const TOP_EMPTY_PATTERN = [
  ["empty", "empty", "empty"],
  ["any", "any", "any"],
  ["any", "any", "any"],
];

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
      typeof (window as any).__editorTest__.save_scene_asset === "function" &&
      typeof (window as any).__editorTest__.get_asset_document_json === "function",
    undefined,
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.waitForTimeout(1000);
}

async function openMenu(page: Page, label: string): Promise<Locator> {
  const trigger = page.locator(
    `[data-testid="menu-${label.toLowerCase()}"] .menu-trigger`,
  );
  await expect(trigger).toBeVisible({ timeout: 30_000 });
  const dropdown = page.locator('[data-testid="menu-dropdown"]');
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

async function seedLevel(page: Page): Promise<string> {
  return page.evaluate(
    async (args: {
      assetName: string;
      autoLayerId: string;
      autoLayerName: string;
      sourceLayerId: string;
      tilesetId: string;
      pattern: string[][][];
    }): Promise<string> => {
      const w = window as any;
      const entry = JSON.parse(
        await (w as any).__editorTest__.create_scene_asset(args.assetName, "level"),
      );
      await (w as any).__editorTest__.open_scene_asset(entry.asset_id);
      const filled = (x: number, y: number) => ({
        tileset_id: args.tilesetId,
        local_index: 0,
      });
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
              "0,0": filled(0, 0),
              "1,0": filled(1, 0),
              "2,0": filled(2, 0),
              "1,1": filled(1, 1),
            },
            order: 0,
            generation: 4,
            grid_width: 5,
            grid_height: 3,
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
                pattern: args.pattern,
                output: [{ tileset_id: args.tilesetId, local_index: 7 }],
              },
            ],
            cached: {},
            source_generation: 0,
          },
        ],
      };
      await (w as any).__editorTest__.set_asset_document_wasm(JSON.stringify(doc));
      await (w as any).__editorTest__.save_scene_asset();
      return entry.asset_id as string;
    },
    {
      assetName: ASSET_NAME,
      autoLayerId: AUTO_LAYER_ID,
      autoLayerName: AUTO_LAYER_NAME,
      sourceLayerId: SOURCE_LAYER_ID,
      tilesetId: TILESET_ID,
      pattern: TOP_EMPTY_PATTERN,
    },
  );
}

async function enterAuthoringOnSeeded(page: Page, assetId: string): Promise<void> {
  const dropdown = await openMenu(page, "Tools");
  await dropdown
    .locator('[data-testid="menu-item-project-asset-browser"]')
    .click();
  await expect(page.locator('[data-testid="project-asset-browser"]')).toBeVisible({
    timeout: 30_000,
  });
  const row = page.locator(`[data-testid="asset-row-${assetId}"]`);
  await expect(row).toBeVisible({ timeout: 90_000 });
  await row.locator('[data-testid="asset-open-btn"]').click();
  await expect(page.locator('[data-testid="asset-authoring-view"]')).toBeVisible({
    timeout: 60_000,
  });
}

async function openAutoLayerPanel(page: Page): Promise<Locator> {
  const assetId = await seedLevel(page);
  await enterAuthoringOnSeeded(page, assetId);
  const dropdown = await openMenu(page, "Tools");
  await dropdown
    .getByRole("menuitem", { name: "Auto Layer Panel", exact: true })
    .click();
  const panel = page.locator(".auto-layer-panel");
  await expect(panel).toBeVisible({ timeout: 15_000 });
  return panel;
}

/** Read the focused asset document back through the bridge (post-effect read). */
async function readDoc(page: Page): Promise<any> {
  return page.evaluate(async () => {
    const t = (window as any).__editorTest__;
    return JSON.parse(await t.get_asset_document_json());
  });
}

function layerById(doc: any, id: string): any {
  return doc.layers.find((l: any) => l.id === id);
}

test.describe("TASK-769 terrain-rule preview", { tag: ["@domain"] }, () => {
  test.beforeEach(async ({ page }) => {
    await boot(page);
  });

  test("toggle input/result in same framing highlights only affected cells", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    const panel = await openAutoLayerPanel(page);

    await panel.locator('[data-testid="auto-layer-preview-btn"]').click();
    const preview = panel.locator('[data-testid="auto-layer-preview"]');
    await expect(preview).toBeVisible({ timeout: 30_000 });
    await expect(preview).toHaveAttribute("data-view", "result");
    await expect(
      panel.locator('[data-testid="auto-layer-preview-affected-count"]'),
    ).toContainText("3 affected cells");

    // Only the three top-row cells are affected; (1,1) is not.
    for (const [x, y] of [
      [0, 0],
      [1, 0],
      [2, 0],
    ]) {
      const cell = panel.locator(`[data-testid="preview-cell-${x}-${y}"]`);
      await expect(cell).toHaveAttribute("data-affected", "true");
      await expect(cell).toHaveText("7");
    }
    const unaffected = panel.locator('[data-testid="preview-cell-1-1"]');
    await expect(unaffected).toHaveAttribute("data-affected", "false");
    await expect(unaffected).toHaveText("");

    // Same framing: the container box is unchanged across the toggle.
    const resultBox = await preview.boundingBox();
    expect(resultBox).not.toBeNull();
    await panel
      .locator('[data-testid="auto-layer-preview-view-input"]')
      .click();
    await expect(preview).toHaveAttribute("data-view", "input");
    const inputBox = await preview.boundingBox();
    expect(inputBox).not.toBeNull();
    expect(Math.abs(inputBox!.x - resultBox!.x)).toBeLessThan(1);
    expect(Math.abs(inputBox!.width - resultBox!.width)).toBeLessThan(1);
    expect(Math.abs(inputBox!.height - resultBox!.height)).toBeLessThan(1);

    // Input view shows the manual intention; affected stay highlighted.
    await expect(panel.locator('[data-testid="preview-cell-1-1"]')).toHaveText("0");
    const inputTop = panel.locator('[data-testid="preview-cell-0-0"]');
    await expect(inputTop).toHaveText("0");
    await expect(inputTop).toHaveAttribute("data-affected", "true");

    // Back to result in the same framing.
    await panel
      .locator('[data-testid="auto-layer-preview-view-result"]')
      .click();
    await expect(preview).toHaveAttribute("data-view", "result");
    await expect(panel.locator('[data-testid="preview-cell-0-0"]')).toHaveText("7");
    await expect(panel.locator(".auto-layer-error")).toHaveCount(0);
  });

  test("cancel discards the preview without applying", async ({ page }) => {
    test.setTimeout(600_000);
    const panel = await openAutoLayerPanel(page);

    await panel.locator('[data-testid="auto-layer-preview-btn"]').click();
    const preview = panel.locator('[data-testid="auto-layer-preview"]');
    await expect(preview).toBeVisible({ timeout: 30_000 });

    await panel.locator('[data-testid="auto-layer-preview-cancel"]').click();
    await expect(preview).toBeHidden({ timeout: 15_000 });

    // Nothing was written: cache still empty, manual layer intact.
    const doc = await readDoc(page);
    const auto = layerById(doc, AUTO_LAYER_ID);
    const source = layerById(doc, SOURCE_LAYER_ID);
    expect(auto.cached).toEqual({});
    expect(auto.source_generation).toBe(0);
    expect(Object.keys(source.grid).sort()).toEqual(["0,0", "1,0", "1,1", "2,0"]);
    expect(source.generation).toBe(4);
    await expect(panel.locator(".auto-layer-error")).toHaveCount(0);
  });

  test("apply writes previewed cells idempotently, manual layer intact", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    const panel = await openAutoLayerPanel(page);

    await panel.locator('[data-testid="auto-layer-preview-btn"]').click();
    await expect(panel.locator('[data-testid="auto-layer-preview"]')).toBeVisible({
      timeout: 30_000,
    });
    await panel.locator('[data-testid="auto-layer-preview-apply"]').click();
    await expect(panel.locator('[data-testid="auto-layer-preview"]')).toBeHidden({
      timeout: 30_000,
    });
    await expect(panel.locator(".auto-layer-error")).toHaveCount(0);
    await expect(panel.locator(".stale-banner")).toBeHidden({ timeout: 30_000 });

    const doc = await readDoc(page);
    const auto = layerById(doc, AUTO_LAYER_ID);
    const source = layerById(doc, SOURCE_LAYER_ID);
    expect(auto.cached).toEqual({
      "0,0": { tileset_id: TILESET_ID, local_index: 7 },
      "1,0": { tileset_id: TILESET_ID, local_index: 7 },
      "2,0": { tileset_id: TILESET_ID, local_index: 7 },
    });
    expect(auto.source_generation).toBe(4);
    expect(Object.keys(source.grid).sort()).toEqual(["0,0", "1,0", "1,1", "2,0"]);
    expect(source.generation).toBe(4);

    // Idempotent: a fresh preview now reports zero affected cells and
    // re-applying keeps the same three cached cells (no accumulation).
    await panel.locator('[data-testid="auto-layer-preview-btn"]').click();
    await expect(
      panel.locator('[data-testid="auto-layer-preview-affected-count"]'),
    ).toContainText("0 affected cells", { timeout: 30_000 });
    await panel.locator('[data-testid="auto-layer-preview-apply"]').click();
    await expect(panel.locator('[data-testid="auto-layer-preview"]')).toBeHidden({
      timeout: 30_000,
    });
    const doc2 = await readDoc(page);
    expect(layerById(doc2, AUTO_LAYER_ID).cached).toEqual(auto.cached);
    expect(layerById(doc2, SOURCE_LAYER_ID).grid).toEqual(source.grid);
  });
});
