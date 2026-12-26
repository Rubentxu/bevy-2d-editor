import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task69-asset-navigator (TASK-69) — AssetNavigator honesty + menu links.
 *
 * Exercises the REAL flows only (no bridge shortcuts for the actions
 * under test; bridges are used solely to seed fixture state and to
 * cross-check counts against the engine's own list functions):
 *
 *  - Every navigator row is a real <button> with an accessible name
 *    and a stable testid; the decorative Built-in rows (Primitives /
 *    Samples, hardcoded count 0, no surface anywhere in the app) are
 *    gone, folder included.
 *  - Scenes / Files rows expand inline lists of the real collection
 *    items; badge counts equal the rendered item counts.
 *  - Scene Assets row opens the ProjectAssetBrowser surface
 *    (asset-authoring mode); Code row opens the CodeEditor surface;
 *    Tilesets row opens the TilesetPanel surface.
 *  - Tileset/Files counts are never a fake 0 when data exists: a
 *    tileset seeded through the bridge (the panel's own create flow
 *    has a pre-existing contract bug — see the Tilesets test) and a
 *    PNG seeded through the import bridge both move their badges to
 *    the real count.
 *  - Tools > Project Asset Browser and Tools > Schema Authoring are
 *    enabled (no longer disabled) and land on their real surfaces:
 *    the asset browser and the inspector's SchemaAuthoringPanel.
 *
 * Config: playwright.task69.config.ts (port 5246).
 */

const WASM_LOAD_TIMEOUT = 120_000;
// 1x1 transparent PNG.
const TINY_PNG_B64 =
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8Xw8AAwMCAO+ip1sAAAAASUVORK5CYII=";

async function boot(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.waitForFunction(
    () =>
      typeof (window as any).__editorTest__.load_scene_json === "function" &&
      typeof (window as any).__editorTest__.import_asset_file === "function" &&
      typeof (window as any).__editorTest__.list_tilesets === "function" &&
      typeof (window as any).__setEditorMode === "function",
    undefined,
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.waitForTimeout(1000);
}

function sectionButton(page: Page, key: string) {
  return page.getByTestId(`asset-navigator-section-${key}`);
}

function sectionBadge(page: Page, key: string) {
  return page.getByTestId(`asset-navigator-count-${key}`);
}

async function bridgeTilesetCount(page: Page): Promise<number> {
  return page.evaluate(async () => {
    const raw = await (window as any).__editorTest__.list_tilesets();
    const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
    const arr = Array.isArray(parsed) ? parsed : (parsed?.tilesets ?? []);
    return arr.length;
  });
}

async function bridgeSceneNames(page: Page): Promise<string[]> {
  return page.evaluate(() => {
    const raw = (window as any).__editorTest__.list_scenes_extended();
    const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
    const arr = Array.isArray(parsed) ? parsed : (parsed?.scenes ?? []);
    return arr.map((s: any) => s.name as string);
  });
}

/**
 * Ensure-open poll scoped by the menu aria-label: the trigger is a
 * toggle and hovering it schedules an open after 200ms, so a blind
 * click can toggle the menu closed on slow runners. `label` is the
 * lowercase testid suffix; the aria-label capitalizes it.
 */
async function openMenu(page: Page, label: string) {
  const trigger = page.locator(`[data-testid="menu-${label}"] .menu-trigger`);
  const ariaLabel = label.charAt(0).toUpperCase() + label.slice(1);
  const dropdown = page.locator(
    `[data-testid="menu-dropdown"][aria-label="${ariaLabel} menu"]`,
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

test.describe("TASK-69 asset navigator honesty", () => {
  test.beforeEach(async ({ page }) => {
    await boot(page);
  });

  test("rows are real buttons; decorative Built-in rows are gone; counts come from live state", async ({
    page,
  }) => {
    const navigator = page.getByTestId("asset-navigator");
    await expect(navigator).toBeVisible({ timeout: 30_000 });

    // No surface exists for Primitives/Samples anywhere in the app:
    // the rows (and their Built-in folder) must not render at all.
    await expect(
      page.getByTestId("asset-navigator-section-primitives"),
    ).toHaveCount(0);
    await expect(
      page.getByTestId("asset-navigator-section-samples"),
    ).toHaveCount(0);
    await expect(
      page.getByTestId("asset-navigator-folder-builtin"),
    ).toHaveCount(0);

    // Exactly the five real Project rows, each a real <button> with an
    // accessible name containing its label.
    const rows = navigator.locator(
      'button[data-testid^="asset-navigator-section-"]',
    );
    await expect(rows).toHaveCount(5);
    for (const [key, label] of [
      ["scenes", "Scenes"],
      ["scene-assets", "Scene Assets"],
      ["code", "Code"],
      ["tilesets", "Tilesets"],
      ["files", "Files"],
    ] as const) {
      const row = sectionButton(page, key);
      await expect(row).toBeVisible();
      const tag = await row.evaluate((e) => e.tagName);
      expect(tag, `${key} row is a <button>`).toBe("BUTTON");
      await expect(
        page.getByRole("button", { name: new RegExp(label) }),
      ).toBeVisible();
    }

    // Tileset badge equals the engine's own tileset list length —
    // no literal count.
    await expect
      .poll(
        async () => {
          const badge = await sectionBadge(page, "tilesets").textContent();
          return badge?.trim();
        },
        { timeout: 30_000 },
      )
      .toBe(String(await bridgeTilesetCount(page)));
  });

  test("Scenes row expands the real scene list by keyboard", async ({
    page,
  }) => {
    // Seed one registry scene through the bridge (fixture setup only):
    // a fresh editor's extended scene registry is empty even though an
    // Untitled scene is mounted, so without a seeded scene there is no
    // real data for the badge/list to agree on.
    // TASK-537 oracle correction: creating a scene no longer hides
    // the provisional boot scene, so the Assets list (fed by the
    // same reconciled useScenes list as the tabs) legitimately shows
    // boot scene + seeded scene while the bridge registry holds only
    // the seeded one. The honesty contract is now: every registered
    // bridge scene is listed, and the badge equals the listed rows.
    await page.evaluate(() => (window as any).__editorTest__.scene_create("t69-scene-a"));
    await expect
      .poll(async () => (await bridgeSceneNames(page)).length, {
        timeout: 15_000,
      })
      .toBeGreaterThan(0);

    const row = sectionButton(page, "scenes");
    await expect(row).toBeVisible({ timeout: 30_000 });
    await row.focus();
    await expect(row).toBeFocused();
    await page.keyboard.press("Enter");

    const items = page.getByTestId("asset-navigator-items-scenes");
    await expect(items).toBeVisible({ timeout: 15_000 });
    const bridgeNames = await bridgeSceneNames(page);
    await expect
      .poll(async () => items.locator("li").count(), { timeout: 15_000 })
      .toBeGreaterThanOrEqual(bridgeNames.length);
    const listed = await items.locator("li").allTextContents();
    for (const name of bridgeNames) {
      expect(listed).toContain(name);
    }
    await expect(sectionBadge(page, "scenes")).toHaveText(
      String(listed.length),
    );
  });

  test("Files row lists a seeded asset file; badge is not a fake zero", async ({
    page,
  }) => {
    await page.evaluate(async (b64: string) => {
      const bytes = Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
      await (window as any).__editorTest__.import_asset_file(
        "t69-seed.png",
        "image/png",
        bytes,
      );
    }, TINY_PNG_B64);

    await sectionButton(page, "files").click();
    const items = page.getByTestId("asset-navigator-items-files");
    await expect(items).toBeVisible({ timeout: 15_000 });
    await expect(items.locator("li")).toContainText(["t69-seed.png"], {
      timeout: 30_000,
    });
    await expect(sectionBadge(page, "files")).toHaveText(
      String(await items.locator("li").count()),
    );
    const count = Number(await sectionBadge(page, "files").textContent());
    expect(count).toBeGreaterThan(0);
  });

  test("Scene Assets row opens the Project Asset Browser surface", async ({
    page,
  }) => {
    await sectionButton(page, "scene-assets").click();
    await expect(page.getByTestId("project-asset-browser")).toBeVisible({
      timeout: 30_000,
    });
    await expect(page.getByTestId("project-asset-browser")).toContainText(
      "Project Assets",
    );
  });

  test("Code row opens the CodeEditor surface", async ({ page }) => {
    await sectionButton(page, "code").click();
    await expect(
      page.locator('[data-testid="code-editor"]').first(),
    ).toBeVisible({ timeout: 30_000 });
  });

  test("Tilesets row opens the TilesetPanel; badge matches the bridge list", async ({
    page,
  }) => {
    // Seed one tileset through the bridge (fixture setup only) using
    // the contract-correct TilesetAsset shape ({metadata:{id,...}}).
    // The two pre-existing bugs that originally prevented listing
    // (flat createTileset payload; double-prefix list_tilesets) were
    // fixed by TASK-75, so the seeded tileset now lists for real and
    // the badge must match the bridge count with actual data. The
    // panel's own create flow is covered end-to-end by TASK-75's
    // spec; the action under test here is the row opening the panel.
    await page.evaluate(async () => {
      const body = {
        metadata: {
          id: "t69-ts",
          name: "t69-ts",
          image_ref: "assets/tilesets/grass.png",
          tile_width: 16,
          tile_height: 16,
          columns: 16,
          spacing: 0,
          created_at: "2026-01-01T00:00:00Z",
        },
      };
      await (window as any).__editorTest__.save_tileset(JSON.stringify(body));
    });

    await sectionButton(page, "tilesets").click();
    const panel = page.locator(".tileset-panel");
    await expect(panel).toBeVisible({ timeout: 30_000 });
    await expect(panel).toContainText("Tilesets");
    await expect(
      panel.getByRole("button", { name: /New Tileset/ }),
    ).toBeVisible();

    // Badge == engine list length (same source the panel lists).
    await expect
      .poll(
        async () => {
          const badge =
            (await sectionBadge(page, "tilesets").textContent())?.trim() ?? "";
          const bridge = await bridgeTilesetCount(page);
          return badge === String(bridge);
        },
        { timeout: 30_000 },
      )
      .toBe(true);
  });

  test("Tools > Project Asset Browser is enabled and opens the browser", async ({
    page,
  }) => {
    const menu = await openMenu(page, "tools");
    const item = menu.getByRole("menuitem", {
      name: "Project Asset Browser",
    });
    await expect(item).toBeVisible();
    await expect(item).toBeEnabled();
    await item.click();
    await expect(page.getByTestId("project-asset-browser")).toBeVisible({
      timeout: 30_000,
    });
  });

  test("Tools > Schema Authoring is enabled and opens the inspector schema panel", async ({
    page,
  }) => {
    // Fixture scene with one entity (bridge setup only); selection and
    // the menu action itself go through the real UI.
    await page.evaluate(() =>
      (window as any).__editorTest__.load_scene_json(
        JSON.stringify({
          version: "0.1",
          scene_id: "t69-schema-scene",
          name: "T69 Schema Scene",
          entities: [
            { id: "t69-e1", name: "T69 Entity", parent: null, components: [] },
          ],
        }),
      ),
    );
    await page.waitForTimeout(2000);
    await page.locator('[data-testid="hierarchy-entity-t69-e1"]').click();
    await page.waitForTimeout(500);

    const menu = await openMenu(page, "tools");
    const item = menu.getByRole("menuitem", { name: "Schema Authoring" });
    await expect(item).toBeVisible();
    await expect(item).toBeEnabled();
    await item.click();

    await expect(page.locator(".schema-authoring-panel")).toBeVisible({
      timeout: 30_000,
    });
    await expect(page.locator(".schema-authoring-panel")).toContainText(
      "Create New Schema",
    );
  });
});
