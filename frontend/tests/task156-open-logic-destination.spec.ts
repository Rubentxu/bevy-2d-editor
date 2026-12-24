/**
 * TASK-156 — "Open Logic" opens the graph bound to the entity, not
 * the recipe picker (F-11/P-08).
 *
 * Root cause (measured in the pre-fix tree): Hierarchy's Open Logic
 * called `handleOpenBoundLogic`, which discarded the entity id and
 * only switched mode; `LogicGraphEditor` then always mounted on the
 * RecipePicker (`pickerDone=false`), so the bound graph never showed.
 *
 * Journey (real GUI clicks only, no bridge seeding):
 *   1. Open the `demo-plataformas` example from the onboarding banner.
 *      Its scene binds Player → `lga_recipe_jump`
 *      (`sensor.key_pressed`, …) and Goal → `lga_recipe_proximity`
 *      (`sensor.proximity`, …) via `editor.LogicBinding`.
 *   2. Click Player's "Open Logic" → logic mode shows the jump graph
 *      directly: no RecipePicker, jump nodes on the canvas, and none
 *      of the proximity graph's nodes.
 *   3. Back to scene, click Goal's "Open Logic" → the proximity graph
 *      (the other entity's bound graph, proving per-entity routing).
 *   4. AC2 control: "+ From Recipe" (no bound graph chosen) still
 *      lands on "Choose a Recipe".
 *
 * Node assertions are scoped to `.react-flow__node` (the canvas):
 * the editor's palette lists every node type, so editor-wide text
 * would match both recipes regardless of the loaded graph.
 *
 * Evidence screenshots land in `/tmp/ux-fix-156/` and are inspected
 * after the run.
 *
 * @full — needs the WASM engine and the dev-server `/examples/` route.
 */

import { test, expect, type Page, type Locator } from "@playwright/test";
import { mkdirSync } from "node:fs";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

const SCREENSHOT_DIR = "/tmp/ux-fix-156";
const LOAD_TIMEOUT = 30_000;
const DEMO_ENTITY_NAMES = ["Player", "Ground", "Platform", "Coin", "Goal"];

// TASK-360: the banner's demo button was removed with the banner;
// the File-menu entry is the surviving GUI route to the demo.
async function openDemoFromFileMenu(page: Page): Promise<void> {
  await page.setViewportSize({ width: 1600, height: 1000 });
  await page.goto("/?skip-welcome=1");
  await waitForEditorReady(page);

  await page.locator('[data-testid="menu-file"] .menu-trigger').click();
  const openDemoBtn = page.locator('[data-testid="open-demo-plataformas-btn"]');
  await expect(openDemoBtn).toBeVisible({ timeout: LOAD_TIMEOUT });
  await openDemoBtn.click();

  const panel = page.locator('[data-testid="hierarchy-panel"]');
  await expect(panel).toBeVisible({ timeout: LOAD_TIMEOUT });
  for (const name of DEMO_ENTITY_NAMES) {
    await expect(panel).toContainText(name, { timeout: LOAD_TIMEOUT });
  }
}

/** The Hierarchy row for an entity name, scoped to the panel. */
function entityRow(page: Page, name: string): Locator {
  return page
    .locator('[data-testid="hierarchy-panel"]')
    .locator('[data-testid^="hierarchy-entity-"]', { hasText: name })
    .first();
}

/** The "Open Logic" button inside an entity's Hierarchy row. */
async function openLogicButtonFor(page: Page, name: string): Promise<Locator> {
  const btn = entityRow(page, name).locator(
    '[data-testid^="hierarchy-open-logic-btn-"]',
  );
  await expect(btn).toBeVisible({ timeout: LOAD_TIMEOUT });
  return btn;
}

async function expectCanvasNode(page: Page, label: string): Promise<void> {
  await expect(
    page.locator(".react-flow__node", { hasText: label }).first(),
  ).toBeVisible({ timeout: LOAD_TIMEOUT });
}

async function expectNoCanvasNode(page: Page, label: string): Promise<void> {
  await expect(
    page.locator(".react-flow__node", { hasText: label }),
  ).toHaveCount(0);
}

/** Logic mode with the graph (not the picker) as the only destination. */
async function expectBoundGraphShown(page: Page): Promise<void> {
  await expect(
    page.locator('[data-testid="mode-context-bar-mode"]'),
  ).toHaveText("Logic", { timeout: LOAD_TIMEOUT });
  const editor = page.locator('[data-testid="logic-graph-editor"]');
  await expect(editor).toBeVisible({ timeout: LOAD_TIMEOUT });
  await expect(editor).not.toHaveAttribute("data-logic-state", "recipe-picker");
  await expect(page.locator('[data-testid="recipe-picker"]')).toHaveCount(0);
  await expect(page.locator('[data-testid="recipe-picker-title"]')).toHaveCount(
    0,
  );
}

async function capture(page: Page, fileName: string): Promise<void> {
  mkdirSync(SCREENSHOT_DIR, { recursive: true });
  await page.waitForTimeout(1_000);
  await page.screenshot({
    path: `${SCREENSHOT_DIR}/${fileName}`,
    fullPage: true,
  });
}

test.describe(
  "TASK-156 Open Logic opens the bound graph",
  { tag: ["@full"] },
  () => {
    test("Player Open Logic shows the jump graph; Goal shows the proximity graph", async ({
      page,
    }) => {
      await openDemoFromFileMenu(page);

      // Negative control: unbound Ground has no Open Logic button.
      await expect(
        entityRow(page, "Ground").locator(
          '[data-testid^="hierarchy-open-logic-btn-"]',
        ),
      ).toHaveCount(0);

      // AC1 — Player (bound to lga_recipe_jump) lands on its own graph.
      await (await openLogicButtonFor(page, "Player")).click();
      await expectBoundGraphShown(page);
      await expectCanvasNode(page, "sensor.key_pressed");
      await expectNoCanvasNode(page, "sensor.proximity");
      await capture(page, "player-open-logic-jump-graph.png");

      // Back to scene through the mode bar's visible back action.
      await page.locator('[data-testid="mode-context-bar-back-btn"]').click();
      await expect(
        page.locator('[data-testid="mode-context-bar-mode"]'),
      ).toHaveText("Scene", { timeout: LOAD_TIMEOUT });

      // AC1 routing — Goal (bound to lga_recipe_proximity) lands on the
      // proximity graph, not the previously shown jump graph.
      await (await openLogicButtonFor(page, "Goal")).click();
      await expectBoundGraphShown(page);
      await expectCanvasNode(page, "sensor.proximity");
      await expectNoCanvasNode(page, "sensor.key_pressed");
      await capture(page, "goal-open-logic-proximity-graph.png");
    });

    test("AC2: + From Recipe (no bound graph chosen) still offers Choose a Recipe", async ({
      page,
    }) => {
      await openDemoFromFileMenu(page);

      await page
        .locator('[data-testid="hierarchy-create-from-recipe-btn"]')
        .click();

      const editor = page.locator('[data-testid="logic-graph-editor"]');
      await expect(editor).toHaveAttribute(
        "data-logic-state",
        "recipe-picker",
        {
          timeout: LOAD_TIMEOUT,
        },
      );
      await expect(page.locator('[data-testid="recipe-picker"]')).toBeVisible();
      await expect(
        page.locator('[data-testid="recipe-picker-title"]'),
      ).toHaveText("Choose a Recipe");
      await capture(page, "ac2-from-recipe-picker.png");
    });
  },
);
