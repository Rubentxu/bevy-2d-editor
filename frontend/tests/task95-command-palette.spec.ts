import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task95-command-palette (TASK-95) — command palette (Ctrl+K) honesty:
 *
 *  AC1: the palette finds entities (and files, via the existing Global
 *       Search index) and executing a result really selects/navigates,
 *       proven through the UI (Hierarchy marks the entity selected and
 *       the Inspector shows it).
 *  AC2: Escape closes the palette and focus returns to the element
 *       that opened it (the TASK-90 useDialogKeyboard pattern).
 *  AC3: "Toggle Tileset" is not offered as an executable palette
 *       command (its painting surface is asset authoring — TASK-96;
 *       offering an inert toggle in scene mode is exactly F6).
 *
 * Before the fix: searching an entity name in the palette showed
 * "No matching commands." (F4), Escape stranded focus on <body> (F5)
 * and Toggle Tileset flipped a panel state with no honest palette
 * contract (F6) — all three red on the base commit.
 *
 * Config: playwright.task95.config.ts (port 5280, 1280x800).
 */

const WASM_LOAD_TIMEOUT = 120_000;
const HERO_NAME = "Task95Hero";
const HERO_LOCAL_ID = "task95_ent_hero";

function log95(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK95[${name}] ` + JSON.stringify(data));
}

async function boot(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.waitForFunction(
    () =>
      typeof (window as any).__editorTest__.list_scene_entities === "function" &&
      typeof (window as any).__editorTest__.load_scene_json === "function" &&
      typeof (window as any).__editorTest__.scene_create === "function" &&
      typeof (window as any).__editorTest__.scene_switch === "function" &&
      typeof (window as any).__editorTest__.list_source_files === "function",
    undefined,
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.waitForTimeout(1000);
}

/** Seed a scene holding one named entity (task80 pattern). */
async function seedHeroScene(page: Page): Promise<string> {
  const sceneKey = await page.evaluate(
    async (args: { sceneName: string; heroName: string; heroId: string }) => {
      const w = window as any;
      const key: string = await (w as any).__editorTest__.scene_create(args.sceneName);
      const probe = await (w as any).__editorTest__.scene_switch(key);
      const parsed = typeof probe === "string" ? JSON.parse(probe) : probe;
      if (parsed?.dirty_prompt_required) {
        await (w as any).__editorTest__.scene_switch_commit(key);
      }
      const scene = {
        version: "0.1",
        scene_id: key,
        name: args.sceneName,
        entities: [
          {
            id: args.heroId,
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
      return key as string;
    },
    { sceneName: "Task95 Scene", heroName: HERO_NAME, heroId: HERO_LOCAL_ID },
  );
  await page.waitForTimeout(500);

  // Bridge cross-check: the entity the palette must find really exists.
  const stableId = await page.evaluate(
    (args: { sceneId: string; heroName: string }) => {
      const raw = (window as any).__editorTest__.list_scene_entities(args.sceneId);
      const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
      const hit = (parsed as any[]).find((e) => e?.name === args.heroName);
      return hit ? String(hit.stable_id) : "";
    },
    { sceneId: sceneKey, heroName: HERO_NAME },
  );
  expect(stableId).toBeTruthy();
  log95("seeded", { sceneKey, stableId });
  return stableId;
}

async function openPaletteFromButton(page: Page) {
  const button = page.locator(".menubar-search-button");
  await expect(button).toBeVisible({ timeout: 10_000 });
  await button.click();
  const palette = page.locator('[data-testid="command-palette"]');
  await expect(palette).toBeVisible({ timeout: 10_000 });
  return {
    button,
    palette,
    input: page.locator('[data-testid="command-palette-input"]'),
  };
}

test.describe("TASK-95 command palette", () => {
  test("AC1: palette finds an entity by name and selecting it selects the entity in the UI", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    await boot(page);
    const stableId = await seedHeroScene(page);

    const { palette, input } = await openPaletteFromButton(page);
    await input.fill(HERO_NAME);

    const entityRow = palette.locator(
      `[data-testid="command-palette-result-entity-${stableId}"]`,
    );
    await expect(entityRow).toBeVisible({ timeout: 15_000 });

    await entityRow.click();
    await expect(palette).toBeHidden({ timeout: 10_000 });

    // Observable effect: Hierarchy marks the row selected…
    const hierarchyRow = page.locator(
      `[data-testid="hierarchy-entity-${stableId}"]`,
    );
    await expect(hierarchyRow).toBeVisible({ timeout: 15_000 });
    await expect(hierarchyRow).toHaveAttribute("aria-selected", "true", {
      timeout: 15_000,
    });
    // …and the Inspector shows the selected entity. Since TASK-366
    // the raw id is tooltip detail, not headline text: the Identity
    // id chip (keyed by entity id, rendered only for the selected
    // entity) reads "ID" and carries the id in its title.
    const idChip = page.locator(
      `[data-testid="entity-id-display-${HERO_LOCAL_ID}"]`,
    );
    await expect(idChip).toHaveText("ID", { timeout: 15_000 });
    await expect(idChip).toHaveAttribute(
      "title",
      `Entity ID: ${HERO_LOCAL_ID}`,
    );
    log95("entity-selected", { stableId });
  });

  test("AC1: palette executes a command by keyboard (regression)", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    await boot(page);
    await seedHeroScene(page);

    const { palette, input } = await openPaletteFromButton(page);
    await input.fill("Save");
    const saveRow = palette.locator(
      '[data-testid="command-palette-item-file.save"]',
    );
    await expect(saveRow).toBeVisible({ timeout: 15_000 });

    await input.press("Enter");
    await expect(palette).toBeHidden({ timeout: 10_000 });
    log95("command-enter-ok", {});
  });

  test("AC2: Escape closes the palette and focus returns to the opener", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    await boot(page);

    const button = page.locator(".menubar-search-button");
    await expect(button).toBeVisible({ timeout: 10_000 });
    await button.focus();
    await expect(button).toBeFocused();

    await page.keyboard.press("Control+K");
    const palette = page.locator('[data-testid="command-palette"]');
    await expect(palette).toBeVisible({ timeout: 10_000 });
    await expect(
      page.locator('[data-testid="command-palette-input"]'),
    ).toBeFocused();

    await page.keyboard.press("Escape");
    await expect(palette).toBeHidden({ timeout: 10_000 });
    await expect(button).toBeFocused({ timeout: 10_000 });
    log95("focus-restored", {});
  });

  test("AC3: Toggle Tileset is not offered as an executable palette command in scene mode", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    await boot(page);
    await seedHeroScene(page);

    const { palette, input } = await openPaletteFromButton(page);
    await input.fill("Toggle Tileset");

    // No actionable Toggle Tileset row in the palette (F6 honesty):
    // painting belongs to asset authoring (TASK-96), so the palette
    // must not promise a scene-mode toggle it cannot deliver.
    await expect(
      palette.locator(
        '[data-testid="command-palette-item-view.toggle-tileset"]',
      ),
    ).toHaveCount(0);
    const rows = palette.locator(".search-result-row");
    const count = await rows.count();
    for (let i = 0; i < count; i++) {
      await expect(rows.nth(i)).not.toContainText("Toggle Tileset");
    }
    log95("tileset-not-offered", { rows: count });

    await page.keyboard.press("Escape");
    await expect(palette).toBeHidden({ timeout: 10_000 });
  });
});
