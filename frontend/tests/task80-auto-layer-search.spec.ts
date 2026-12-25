import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task80-auto-layer-search (TASK-80) — the six WASM exports the GUI calls
 * but engine-bridge never assigned to `window`:
 *   is_auto_layer_stale_wasm, regenerate_auto_layer_wasm,
 *   add_auto_rule_wasm, update_auto_rule_wasm, remove_auto_rule_wasm
 *   (crates/editor-bevy/src/wasm_auto_layer.rs) and
 *   list_scene_entities (crates/editor-bevy/src/lib.rs).
 *
 * Before TASK-80 every AutoLayerPanel operation failed with
 * "export not available", the stale banner never appeared, and entity
 * search in SearchTab/useGlobalSearch silently returned nothing.
 * The pre-existing auto-layer.spec.ts only checked panel render.
 *
 * This spec exercises REAL operations:
 *  1. Bridge level: seed a level asset with a TileLayer + AutoLayer
 *     (stale by construction), then add/update/remove a rule and
 *     regenerate through the exact window bindings the panel calls,
 *     asserting the returned document mutations and stale transitions.
 *  2. Panel UI: open the seeded asset in asset-authoring mode, toggle
 *     the Auto Layer panel, see the stale banner, click "+ Add Rule"
 *     (Rules count grows, no error) and Regenerate (banner clears).
 *  3. Entity search UI: load a scene with a named entity, verify
 *     `list_scene_entities` returns it, then search by name in the
 *     bottom-dock search tab and assert the entity result row renders.
 *
 * Seeding uses existing bridges only (create_scene_asset →
 * open_scene_asset → set_asset_document_wasm → save_scene_asset, whose
 * save step syncs the asset body cache the auto-layer exports read).
 *
 * Config: playwright.task80.config.ts (port 5263).
 */

const WASM_LOAD_TIMEOUT = 120_000;
const AUTO_LAYER_ID = "task80-auto";
const SOURCE_LAYER_ID = "task80-src";
const TILESET_ID = "task80-ts";
const HERO_NAME = "Task80Hero";

const ALL_ANY_PATTERN = [
  ["any", "any", "any"],
  ["any", "any", "any"],
  ["any", "any", "any"],
];

async function boot(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  // AC1: all six TASK-80 bindings are assigned during engine init.
  await page.waitForFunction(
    () =>
      typeof (window as any).__editorTest__.is_auto_layer_stale_wasm === "function" &&
      typeof (window as any).__editorTest__.regenerate_auto_layer_wasm === "function" &&
      typeof (window as any).__editorTest__.add_auto_rule_wasm === "function" &&
      typeof (window as any).__editorTest__.update_auto_rule_wasm === "function" &&
      typeof (window as any).__editorTest__.remove_auto_rule_wasm === "function" &&
      typeof (window as any).__editorTest__.list_scene_entities === "function",
    undefined,
    { timeout: WASM_LOAD_TIMEOUT },
  );
}

interface SeedResult {
  assetId: string;
  logicalPath: string;
  staleBefore: boolean;
  rulesAfterAdd: number;
  addedRuleLocalIndex: number;
  staleAfterRegen: boolean;
  rulesAfterUpdate: number;
  updatedRuleLocalIndex: number;
  rulesAfterRemove: number;
}

/**
 * Seed a level asset with a source TileLayer (one tile, generation 3)
 * and an AutoLayer whose cache predates it (source_generation 0 — stale),
 * then run add → regenerate → update → remove through the real bridges.
 */
async function seedAndExerciseAutoLayer(page: Page): Promise<SeedResult> {
  return page.evaluate(
    async (args: {
      autoLayerId: string;
      sourceLayerId: string;
      tilesetId: string;
      allAnyPattern: string[][][];
    }): Promise<SeedResult> => {
      const w = window as any;
      const entry = JSON.parse(
        await (w as any).__editorTest__.create_scene_asset("task80-level", "level"),
      );
      const assetId: string = entry.asset_id;
      const logicalPath: string = entry.logical_path;

      await (w as any).__editorTest__.open_scene_asset(assetId);
      const doc = {
        asset_id: assetId,
        logical_path: logicalPath,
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
            name: "Task80 Auto",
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
      // save_scene_asset persists the body AND syncs the asset body
      // cache keyed by logical_path — the cache the auto-layer exports
      // read (set_asset_document_wasm alone only updates the session).
      await (w as any).__editorTest__.save_scene_asset();

      const autoOf = (d: any) =>
        d.layers.find(
          (l: any) => l.kind === "auto" && l.id === args.autoLayerId,
        );

      const staleBefore: boolean = await (w as any).__editorTest__.is_auto_layer_stale_wasm(
        logicalPath,
        args.autoLayerId,
      );

      const addedRule = {
        pattern: args.allAnyPattern,
        output: [{ tileset_id: args.tilesetId, local_index: 7 }],
      };
      const afterAdd = JSON.parse(
        await (w as any).__editorTest__.add_auto_rule_wasm(
          logicalPath,
          args.autoLayerId,
          JSON.stringify(addedRule),
        ),
      );

      await (w as any).__editorTest__.regenerate_auto_layer_wasm(logicalPath, args.autoLayerId);
      const staleAfterRegen: boolean = await (w as any).__editorTest__.is_auto_layer_stale_wasm(
        logicalPath,
        args.autoLayerId,
      );

      const updatedRule = {
        pattern: args.allAnyPattern,
        output: [{ tileset_id: args.tilesetId, local_index: 9 }],
      };
      const afterUpdate = JSON.parse(
        await (w as any).__editorTest__.update_auto_rule_wasm(
          logicalPath,
          args.autoLayerId,
          0,
          JSON.stringify(updatedRule),
        ),
      );
      const afterRemove = JSON.parse(
        await (w as any).__editorTest__.remove_auto_rule_wasm(logicalPath, args.autoLayerId, 1),
      );

      return {
        assetId,
        logicalPath,
        staleBefore,
        rulesAfterAdd: autoOf(afterAdd).rules.length,
        addedRuleLocalIndex: autoOf(afterAdd).rules[1].output[0].local_index,
        staleAfterRegen,
        rulesAfterUpdate: autoOf(afterUpdate).rules.length,
        updatedRuleLocalIndex:
          autoOf(afterUpdate).rules[0].output[0].local_index,
        rulesAfterRemove: autoOf(afterRemove).rules.length,
      };
    },
    {
      autoLayerId: AUTO_LAYER_ID,
      sourceLayerId: SOURCE_LAYER_ID,
      tilesetId: TILESET_ID,
      allAnyPattern: ALL_ANY_PATTERN,
    },
  );
}

/** Open the bottom dock and switch to the search tab (mirrors global-search-actions.spec). */
async function openSearchTab(page: Page): Promise<void> {
  await page.evaluate(() => {
    const overlay = document.querySelector('[data-testid="welcome-overlay"]');
    if (overlay instanceof HTMLElement) {
      overlay.remove();
    }
  });
  await expect(page.locator('[data-testid="welcome-overlay"]')).toHaveCount(0);

  const searchTab = page.locator('[data-testid="bottom-dock-tab-search"]');
  const searchInput = page.locator('[data-testid="global-search-input"]');
  if (await searchTab.isVisible().catch(() => false)) {
    await searchTab.click();
    await expect(searchInput).toBeVisible({ timeout: 10_000 });
    return;
  }

  // F7 toggles the bottom dock (useKeyboardShortcuts -> toggleBottom):
  // press until the mounted dock actually shows the search tab.
  for (let attempt = 0; attempt < 2; attempt++) {
    await page.keyboard.press("F7");
    try {
      await expect
        .poll(async () => searchTab.isVisible().catch(() => false), {
          timeout: 3_000,
          intervals: [200],
          message: "bottom dock search tab after F7",
        })
        .toBe(true);
      break;
    } catch {
      // Dock did not mount on this press; retry the toggle once.
    }
  }
  if (await searchTab.isVisible().catch(() => false)) {
    await searchTab.click();
    await expect(searchInput).toBeVisible({ timeout: 10_000 });
  }
}

test.describe("TASK-80 auto-layer bridge + entity search", () => {
  test("auto-layer exports perform real add/regenerate/update/remove and stale transitions", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    await boot(page);

    const result = await seedAndExerciseAutoLayer(page);

    // Seeded stale (cache generation 0 vs source generation 3).
    expect(result.staleBefore).toBe(true);
    // add_auto_rule appended the rule to the returned document.
    expect(result.rulesAfterAdd).toBe(2);
    expect(result.addedRuleLocalIndex).toBe(7);
    // regenerate cleared the stale flag.
    expect(result.staleAfterRegen).toBe(false);
    // update_auto_rule replaced rule 0's output tile.
    expect(result.rulesAfterUpdate).toBe(2);
    expect(result.updatedRuleLocalIndex).toBe(9);
    // remove_auto_rule dropped the appended rule.
    expect(result.rulesAfterRemove).toBe(1);
  });

  test("Auto Layer panel adds a rule and regenerates through the UI", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    await boot(page);

    // Seed a fresh stale asset via bridges (no rules exercised yet, so
    // the panel starts from the seeded single rule).
    const seeded = await page.evaluate(
      async (args: {
        autoLayerId: string;
        sourceLayerId: string;
        tilesetId: string;
        allAnyPattern: string[][][];
      }) => {
        const w = window as any;
        const entry = JSON.parse(
          await (w as any).__editorTest__.create_scene_asset("task80-panel-level", "level"),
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
              name: "Task80 Auto",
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
        await (w as any).__editorTest__.save_scene_asset();
        return { assetId: entry.asset_id, logicalPath: entry.logical_path };
      },
      {
        autoLayerId: AUTO_LAYER_ID,
        sourceLayerId: SOURCE_LAYER_ID,
        tilesetId: TILESET_ID,
        allAnyPattern: ALL_ANY_PATTERN,
      },
    );

    // Enter asset-authoring mode: the ProjectAssetBrowser mounts and
    // its catalog poll picks up the seeded entry. Open it through the
    // UI so React state (assetDoc) holds the seeded document.
    await page.waitForFunction(
      () => typeof (window as any).__setEditorMode === "function",
      undefined,
      { timeout: WASM_LOAD_TIMEOUT },
    );
    await page.evaluate(() =>
      (window as any).__setEditorMode("asset-authoring"),
    );
    const row = page.locator(`[data-testid="asset-row-${seeded.assetId}"]`);
    await expect(row).toBeVisible({ timeout: 30_000 });
    await row.locator('[data-testid="asset-open-btn"]').click();
    // The opened asset is only usable once its authoring view mounted
    // the seeded document (name header shows its logical path).
    await expect(
      page.locator('[data-testid="asset-authoring-view"]'),
    ).toBeVisible({ timeout: 30_000 });
    await expect(
      page.locator('[data-testid="authoring-asset-name"]'),
    ).toContainText(seeded.logicalPath, { timeout: 30_000 });

    // Toggle the Auto Layer panel via the command palette (proven
    // pattern from search-command-v2.spec.ts).
    await page.locator(".menubar-search-button").click();
    await expect(page.locator('[data-testid="command-palette"]')).toBeVisible({
      timeout: 5_000,
    });
    const paletteInput = page.locator('[data-testid="command-palette-input"]');
    await paletteInput.fill("Toggle Auto Layer");
    await expect(paletteInput).toHaveValue("Toggle Auto Layer");
    const paletteRow = page
      .locator(".command-palette-list .search-result-row", {
        hasText: "Toggle Auto Layer",
      })
      .first();
    await expect(paletteRow).toBeVisible({ timeout: 10_000 });
    await paletteRow.click();

    const panel = page.locator(".auto-layer-panel");
    await expect(panel).toBeVisible({ timeout: 15_000 });
    await expect(panel).toContainText("Task80 Auto");
    // The stale banner proves is_auto_layer_stale_wasm resolves through
    // the panel (it never appeared before TASK-80).
    await expect(panel.locator(".stale-banner")).toBeVisible({
      timeout: 15_000,
    });
    await expect(panel).toContainText("Rules (1)");

    // Real panel operation: + Add Rule goes through add_auto_rule_wasm.
    await panel.getByRole("button", { name: "+ Add Rule" }).click();
    await expect(panel).toContainText("Rules (2)", { timeout: 15_000 });
    await expect(panel.locator(".auto-layer-error")).toHaveCount(0);

    // Real panel operation: Regenerate clears the stale banner.
    await panel.locator("button.regen-btn").first().click();
    await expect(panel.locator(".stale-banner")).toBeHidden({
      timeout: 30_000,
    });
    await expect(panel.locator(".auto-layer-error")).toHaveCount(0);
  });

  test("entity search by name returns the entity through the UI", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    await boot(page);

    // Seed through the registry: entries are keyed by scene name and
    // only created via scene_create (replace_active_doc's store_to is
    // update-only), which is the map list_scene_entities reads.
    const sceneKey = await page.evaluate(
      async (args: { sceneName: string; heroName: string }) => {
        const w = window as any;
        const key: string = await (w as any).__editorTest__.scene_create(args.sceneName);
        // Make the new scene current (commit past the dirty prompt if asked).
        const probe = await (w as any).__editorTest__.scene_switch(key);
        const probeParsed =
          typeof probe === "string" ? JSON.parse(probe) : probe;
        if (probeParsed?.dirty_prompt_required) {
          await (w as any).__editorTest__.scene_switch_commit(key);
        }
        const scene = {
          version: "0.1",
          scene_id: key,
          name: args.sceneName,
          entities: [
            {
              id: "task80_ent_hero",
              name: args.heroName,
              components: [
                {
                  type_id: "editor.Name",
                  values: { name: args.heroName },
                },
              ],
            },
          ],
        };
        await (w as any).__editorTest__.load_scene_json(JSON.stringify(scene));
        return key;
      },
      { sceneName: "Task80 Scene", heroName: HERO_NAME },
    );
    // Bridge-level cross-check: the export returns the entity. Map to
    // plain primitives inside the page — wasm-bindgen JsValue objects
    // do not always survive Playwright's return serialization intact.
    const readEntities = async () =>
      page.evaluate((sceneId: string) => {
        const raw = (window as any).__editorTest__.list_scene_entities(sceneId);
        const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
        return (parsed as any[]).map((e: any) => ({
          stable_id: String(e?.stable_id ?? ""),
          local_id: String(e?.local_id ?? ""),
          name: String(e?.name ?? ""),
        }));
      }, sceneKey);
    await expect
      .poll(
        async () => (await readEntities()).some((e) => e.name === HERO_NAME),
        {
          timeout: 15_000,
          intervals: [300],
          message: "list_scene_entities returns the seeded hero",
        },
      )
      .toBe(true);
    const entities = await readEntities();
    expect(Array.isArray(entities)).toBe(true);
    expect(entities).toContainEqual(
      expect.objectContaining({ name: HERO_NAME }),
    );

    // UI: search by name in the bottom-dock search tab.
    await openSearchTab(page);
    const searchInput = page.locator('[data-testid="global-search-input"]');
    await expect(searchInput).toBeVisible({ timeout: 10_000 });
    await searchInput.fill(HERO_NAME);
    await expect(searchInput).toHaveValue(HERO_NAME);

    const heroRow = page
      .locator(".search-result-row")
      .filter({ hasText: HERO_NAME });
    await expect(heroRow.first()).toBeVisible({ timeout: 15_000 });
  });
});
