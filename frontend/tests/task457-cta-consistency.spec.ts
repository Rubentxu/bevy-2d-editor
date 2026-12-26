import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * TASK-457 (E-012) — hierarchy header CTAs must read the same in
 * the empty and populated states.
 *
 * Census before the fix (HierarchyPanel literals, duplicated per
 * branch):
 * - Empty scene: header "+ Add Entity (N)" (title "Create new
 *   entity (N)") + body CTA with the same text; the two logic
 *   header buttons were ABSENT.
 * - Populated: header "+ Add Entity (N)" (same divergent title)
 *   plus "+ Logic from recipe" and "Logic State".
 * - The catalog descriptor `edit.new-entity` (TASK-446) declares
 *   label "Add Entity" + shortcut "N", but the panel never
 *   projected it.
 *
 * After the fix all three Add Entity renderings project the
 * catalog label+shortcut through one helper (visible text
 * "+ Add Entity (N)", title "Add Entity (N)"), and the logic
 * header buttons render in both states through the same helper.
 * Their handlers only switch to logic mode, so they work with
 * zero entities. Clicks still route through `onCreateEntity` /
 * the same logic handlers — only labels/presence changed.
 *
 * Not unified (documented in the TASK-457 report): the
 * no-scene-loaded branch (no document to act on), the Inspector's
 * per-entity "Create from Recipe" / "Inspect Runtime Logic"
 * (different surface, selection-gated zone), and the row "Open
 * Logic" (bound-entity-specific action).
 *
 * Config: playwright.task457.config.ts (port 53157).
 */

const WASM_LOAD_TIMEOUT = 120_000;

type CtaText = { text: string; title: string } | null;
type HierarchyCensus = {
  add: CtaText;
  addEmpty: CtaText;
  recipe: CtaText;
  logicState: CtaText;
};

async function boot(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.waitForFunction(
    () =>
      typeof (window as any).__editorTest__.get_scene_snapshot ===
        "function" &&
      typeof (window as any).__editorTest__.load_scene_json === "function",
    undefined,
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.evaluate(() => {
    const active = document.activeElement as HTMLElement | null;
    if (active && typeof active.blur === "function") active.blur();
  });
}

async function seedEmptyScene(page: Page): Promise<void> {
  await page.evaluate(() =>
    (window as any).__editorTest__.load_scene_json(
      JSON.stringify({
        version: "1",
        scene_id: "task457-empty",
        name: "TASK-457 Empty",
        entities: [],
      }),
    ),
  );
  await expect(page.locator('[data-testid="hierarchy-empty-cta"]')).toBeVisible(
    { timeout: 15_000 },
  );
  await expect.poll(() => entityCount(page), { timeout: 15_000 }).toBe(0);
}

async function entityCount(page: Page): Promise<number> {
  return page.evaluate(() => {
    const raw = (window as any).__editorTest__.get_scene_snapshot?.();
    const doc = typeof raw === "string" ? JSON.parse(raw) : raw;
    return doc?.entities?.length ?? -1;
  });
}

async function census(page: Page): Promise<HierarchyCensus> {
  return page.evaluate(() => {
    const panel = document.querySelector('[data-testid="hierarchy-panel"]');
    const grab = (id: string) => {
      const el = panel?.querySelector(`[data-testid="${id}"]`);
      if (!el) return null;
      return {
        text: (el.textContent ?? "").replace(/\s+/g, " ").trim(),
        title: el.getAttribute("title") ?? "",
      };
    };
    return {
      add: grab("add-entity-btn"),
      addEmpty: grab("add-entity-btn-empty"),
      recipe: grab("hierarchy-create-from-recipe-btn"),
      logicState: grab("hierarchy-inspect-runtime-btn"),
    };
  });
}

async function expectLogicMode(page: Page): Promise<void> {
  await expect(
    page.locator('[data-testid="logic-graph-editor"]:visible'),
  ).toBeVisible({ timeout: 15_000 });
  await expect(
    page.locator('[data-testid="mode-context-bar-mode"]'),
  ).toHaveText("Logic", { timeout: 15_000 });
}

async function backToScene(page: Page): Promise<void> {
  await page.locator('[data-testid="mode-context-bar-back-btn"]').click();
  await expect(page.locator('[data-testid="hierarchy-panel"]')).toBeVisible({
    timeout: 15_000,
  });
}

const ADD_ENTITY: CtaText = { text: "+ Add Entity (N)", title: "Add Entity (N)" };
const RECIPE: CtaText = {
  text: "+ Logic from recipe",
  title: "Create a new logic graph from a recipe",
};
const LOGIC_STATE: CtaText = {
  text: "Logic State",
  title: "Inspect runtime logic state",
};

test.describe("TASK-457 hierarchy CTA texts stable across states", () => {
  test("same CTA same text in empty and populated states; Add works in both", async ({
    page,
  }) => {
    await boot(page);
    await seedEmptyScene(page);

    const empty = await census(page);
    expect(empty.add).toEqual(ADD_ENTITY);
    expect(empty.addEmpty).toEqual(ADD_ENTITY);
    expect(empty.recipe).toEqual(RECIPE);
    expect(empty.logicState).toEqual(LOGIC_STATE);

    // The empty-state body CTA creates the first entity.
    await page.locator('[data-testid="add-entity-btn-empty"]').click();
    await expect.poll(() => entityCount(page), { timeout: 15_000 }).toBe(1);
    await expect(
      page.locator('[data-testid="hierarchy-empty-cta"]'),
    ).toHaveCount(0);

    const populated = await census(page);
    expect(populated.add).toEqual(empty.add);
    expect(populated.addEmpty).toBeNull();
    expect(populated.recipe).toEqual(empty.recipe);
    expect(populated.logicState).toEqual(empty.logicState);

    // The header CTA keeps working once populated.
    await page.locator('[data-testid="add-entity-btn"]').click();
    await expect.poll(() => entityCount(page), { timeout: 15_000 }).toBe(2);
  });

  test("logic header CTAs are present and work from the empty state", async ({
    page,
  }) => {
    await boot(page);
    await seedEmptyScene(page);

    await expect(
      page.locator('[data-testid="hierarchy-inspect-runtime-btn"]'),
    ).toBeVisible();
    await page.locator('[data-testid="hierarchy-inspect-runtime-btn"]').click();
    await expectLogicMode(page);
    await backToScene(page);
    await expect.poll(() => entityCount(page), { timeout: 15_000 }).toBe(0);

    await page.locator('[data-testid="hierarchy-create-from-recipe-btn"]').click();
    await expectLogicMode(page);
    await backToScene(page);

    // Populated: the same buttons keep the same action.
    await page.locator('[data-testid="add-entity-btn"]').click();
    await expect.poll(() => entityCount(page), { timeout: 15_000 }).toBe(1);
    await page.locator('[data-testid="hierarchy-inspect-runtime-btn"]').click();
    await expectLogicMode(page);
  });
});
