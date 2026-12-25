import { test, expect, type Page, type Locator } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task75-tilesets (TASK-75) — tilesets work end-to-end through the real
 * TilesetPanel create flow.
 *
 * TASK-69 verified with bridge seeding that two pre-existing bugs broke
 * tilesets end-to-end:
 *  1. `services/tilesets.createTileset` sent a flat object without
 *     `metadata.id` (and without `created_at`), so Rust `save_tileset`
 *     (which deserializes the contractual `TilesetAsset` shape) always
 *     rejected it — the panel's Create button never persisted anything.
 *  2. Rust `list_tilesets` rebuilt `tilesets/<listed>` even though
 *     `store.list()` already returns full store paths
 *     (`tilesets/<id>.tileset.json`), producing the double prefix
 *     `tilesets/tilesets/<id>.tileset.json`; every load missed and the
 *     list was always empty, so the AssetNavigator badge (which reads
 *     the same `listTilesets()` service) never moved.
 *
 * This spec drives the REAL flow only — open the TilesetPanel from the
 * AssetNavigator, create two tilesets through the panel form, and
 * cross-check (read-only bridge reads) that:
 *  - both appear in the panel list with their names,
 *  - `list_tilesets` returns both with contractual metadata (non-empty
 *    id, name, tile dims, created_at) and `load_tileset` round-trips one,
 *  - the AssetNavigator tileset badge equals the real list length (2).
 *
 * No tileset is seeded through the bridge: creation goes through the
 * panel UI, which is the path TASK-75 fixes.
 *
 * Config: playwright.task75.config.ts (port 5250).
 */

const WASM_LOAD_TIMEOUT = 120_000;
const IMAGE_REF = "assets/tilesets/grass.png";
const ALPHA = "t75-grass-alpha";
const BETA = "t75-grass-beta";

async function boot(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.waitForFunction(
    () =>
      typeof (window as any).__editorTest__.list_tilesets === "function" &&
      typeof (window as any).__editorTest__.load_tileset === "function" &&
      typeof (window as any).__setEditorMode === "function",
    undefined,
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.waitForTimeout(1000);
}

/** Read-only cross-check: the engine's own tileset list (awaited). */
async function bridgeTilesets(page: Page): Promise<any[]> {
  return page.evaluate(async () => {
    const raw = await (window as any).__editorTest__.list_tilesets();
    const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
    return Array.isArray(parsed) ? parsed : (parsed?.tilesets ?? []);
  });
}

async function createTilesetViaPanel(
  panel: Locator,
  name: string,
  dims?: { tileWidth: number; columns: number; spacing: number },
): Promise<void> {
  await panel.getByRole("button", { name: /New Tileset/ }).click();
  await panel.getByPlaceholder("Name", { exact: true }).fill(name);
  await expect(panel.getByPlaceholder("Name", { exact: true })).toHaveValue(
    name,
  );
  await panel.getByPlaceholder(/Image path/).fill(IMAGE_REF);
  await expect(panel.getByPlaceholder(/Image path/)).toHaveValue(IMAGE_REF);
  if (dims) {
    await panel
      .getByPlaceholder("Tile W", { exact: true })
      .fill(String(dims.tileWidth));
    await expect(panel.getByPlaceholder("Tile W", { exact: true })).toHaveValue(
      String(dims.tileWidth),
    );
    await panel
      .getByPlaceholder("Columns", { exact: true })
      .fill(String(dims.columns));
    await expect(
      panel.getByPlaceholder("Columns", { exact: true }),
    ).toHaveValue(String(dims.columns));
    await panel
      .getByPlaceholder("Spacing", { exact: true })
      .fill(String(dims.spacing));
    await expect(
      panel.getByPlaceholder("Spacing", { exact: true }),
    ).toHaveValue(String(dims.spacing));
  }
  await panel.getByRole("button", { name: "Create", exact: true }).click();
  // The panel re-lists after a successful create (handleCreate) and
  // closes the form; the new entry must show up in its own list.
  await expect(panel.locator("ul li").filter({ hasText: name })).toBeVisible({
    timeout: 30_000,
  });
}

test.describe("TASK-75 tilesets end-to-end", () => {
  test("creating tilesets from the panel persists them, lists them, and the navigator badge matches", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    await boot(page);

    // Fresh editor: no tilesets yet (bridge read-only cross-check).
    await expect
      .poll(() => bridgeTilesets(page), { timeout: 30_000 })
      .toEqual([]);

    // Open the real TilesetPanel surface from the AssetNavigator row.
    await page.getByTestId("asset-navigator-section-tilesets").click();
    const panel = page.locator(".tileset-panel");
    await expect(panel).toBeVisible({ timeout: 30_000 });
    await expect(panel).toContainText("Tilesets");
    await expect(panel.locator("ul li")).toHaveCount(0);

    // AC1: create two tilesets through the panel form itself.
    await createTilesetViaPanel(panel, ALPHA);
    await createTilesetViaPanel(panel, BETA, {
      tileWidth: 32,
      columns: 4,
      spacing: 2,
    });

    const panelItems = panel.locator("ul li");
    await expect(panelItems).toHaveCount(2);
    await expect(panelItems).toContainText([ALPHA, BETA]);

    // AC2 (bridge side): list_tilesets returns both real entries with
    // contractual metadata — no double-prefixed phantom empty list.
    await expect
      .poll(async () => (await bridgeTilesets(page)).length, {
        timeout: 30_000,
      })
      .toBe(2);
    const listed = await bridgeTilesets(page);
    const byName = new Map(listed.map((t: any) => [t.name, t]));
    for (const name of [ALPHA, BETA]) {
      const entry = byName.get(name);
      expect(entry, `listed tileset ${name}`).toBeTruthy();
      expect(entry.id, `${name} id is non-empty`).toBeTruthy();
      expect(entry.image_ref).toBe(IMAGE_REF);
      expect(entry.created_at, `${name} carries created_at`).toBeTruthy();
    }
    expect(byName.get(ALPHA).tile_width).toBe(16);
    expect(byName.get(BETA).tile_width).toBe(32);
    expect(byName.get(BETA).columns).toBe(4);
    expect(byName.get(BETA).spacing).toBe(2);

    // Persistence round-trip: load_tileset by the listed id returns the
    // same contractual body that was saved.
    const loaded = await page.evaluate(async (id: string) => {
      const raw = await (window as any).__editorTest__.load_tileset(id);
      return typeof raw === "string" ? JSON.parse(raw) : raw;
    }, byName.get(BETA).id);
    expect(loaded.metadata.name).toBe(BETA);
    expect(loaded.metadata.id).toBe(byName.get(BETA).id);
    expect(loaded.metadata.tile_width).toBe(32);

    // AC2 (badge side): the AssetNavigator tileset count equals the
    // real list length — the same source the panel lists. The badge
    // refreshes on an interval, so poll it.
    const badge = page.getByTestId("asset-navigator-count-tilesets");
    await expect
      .poll(
        async () => {
          const text = (await badge.textContent())?.trim();
          const real = (await bridgeTilesets(page)).length;
          return text === String(real) && real === 2;
        },
        { timeout: 30_000 },
      )
      .toBe(true);
  });
});
