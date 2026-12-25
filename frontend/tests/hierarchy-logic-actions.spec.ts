/**
 * Playwright E2E tests for HierarchyPanel logic action buttons (PR4).
 *
 * Coverage:
 * - HierarchyPanel renders the logic action buttons for a scene that
 *   contains a logic-bound entity (editor.LogicBinding component):
 *   "+ Logic from recipe" and "Logic State" in the panel header, plus
 *   "Open Logic" on the bound entity's row only.
 * - Each button is really clicked and switches the editor to logic
 *   mode (LogicGraphEditor mounts and the mode badge reads "Logic").
 *
 * TASK-103 rescue (coverage matrix §2.3): the previous version never
 * created a bound entity nor selected anything, so the open-bound
 * button never existed and tests 2-4 passed in empty. The setup now
 * loads a scene with a bound entity (plus an unbound control entity)
 * and selects the bound one before exercising every action.
 */

import { expect, test, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

const WASM_LOAD_TIMEOUT = 120_000;

const BOUND_ENTITY_ID = "logic-bound-1";
const PLAIN_ENTITY_ID = "plain-1";

async function loadLogicActionsScene(page: Page): Promise<void> {
  await page.evaluate(
    ({ boundId, plainId }) =>
      (window as any).__editorTest__.load_scene_json(
        JSON.stringify({
          version: "0.1",
          scene_id: "hierarchy-logic-actions-test",
          name: "Hierarchy Logic Actions Test",
          entities: [
            {
              id: boundId,
              name: "Logic Entity",
              parent: null,
              components: [
                { type_id: "Transform2D", values: {} },
                {
                  type_id: "editor.LogicBinding",
                  values: { asset_id: "default", version: 1 },
                },
              ],
            },
            {
              id: plainId,
              name: "Plain Entity",
              parent: null,
              components: [{ type_id: "Transform2D", values: {} }],
            },
          ],
        }),
      ),
    { boundId: BOUND_ENTITY_ID, plainId: PLAIN_ENTITY_ID },
  );

  for (const id of [BOUND_ENTITY_ID, PLAIN_ENTITY_ID]) {
    await expect(
      page.locator(`[data-testid="hierarchy-entity-${id}"]`),
    ).toBeVisible({ timeout: 10_000 });
  }
}

async function selectBoundEntity(page: Page): Promise<void> {
  const row = page.locator(
    `[data-testid="hierarchy-entity-${BOUND_ENTITY_ID}"]`,
  );
  // Click the name span, not the row center: the row also hosts the
  // "Open Logic" button, and a center click can land on it and switch
  // to logic mode before the selection assertion runs.
  await row.locator(".name").click();
  await expect(row).toHaveAttribute("aria-selected", "true");
}

/** Every hierarchy logic action funnels into requestMode("logic"). */
async function expectLogicMode(page: Page): Promise<void> {
  await expect(
    page.locator('[data-testid="logic-graph-editor"]:visible'),
  ).toBeVisible();
  await expect(
    page.locator('[data-testid="mode-context-bar-mode"]'),
  ).toHaveText("Logic");
}

test.describe("HierarchyPanel logic action buttons (PR4)", { tag: ["@domain"] }, () => {
  test.beforeEach(async ({ page }) => {
    await page.goto("/?skip-welcome=1");
    await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
      timeout: WASM_LOAD_TIMEOUT,
    });
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    await loadLogicActionsScene(page);
  });

  /**
   * GIVEN a scene with a logic-bound entity selected
   * THEN the header buttons and the bound row's Open Logic button are
   * visible, and the unbound control row has no Open Logic button.
   */
  test("logic action buttons render for the selected bound entity", async ({ page }) => {
    await selectBoundEntity(page);

    await expect(
      page.locator('[data-testid="hierarchy-create-from-recipe-btn"]'),
    ).toBeVisible();
    await expect(
      page.locator('[data-testid="hierarchy-create-from-recipe-btn"]'),
    ).toHaveText("+ Logic from recipe");
    await expect(
      page.locator('[data-testid="hierarchy-inspect-runtime-btn"]'),
    ).toBeVisible();
    await expect(
      page.locator(
        `[data-testid="hierarchy-open-logic-btn-${BOUND_ENTITY_ID}"]`,
      ),
    ).toBeVisible();

    // Negative control: the unbound entity shows neither badge nor button.
    await expect(
      page.locator(`[data-testid="logic-badge-${BOUND_ENTITY_ID}"]`),
    ).toBeVisible();
    await expect(
      page.locator(`[data-testid="hierarchy-open-logic-btn-${PLAIN_ENTITY_ID}"]`),
    ).toHaveCount(0);
  });

  /**
   * GIVEN the bound entity selected
   * WHEN "+ Logic from recipe" is clicked
   * THEN the editor switches to logic mode.
   */
  test("Logic from recipe button switches to logic mode", async ({ page }) => {
    await selectBoundEntity(page);

    await page
      .locator('[data-testid="hierarchy-create-from-recipe-btn"]')
      .click();

    await expectLogicMode(page);
  });

  /**
   * GIVEN the bound entity selected
   * WHEN "Logic State" is clicked
   * THEN the editor switches to logic mode.
   */
  test("Logic State button switches to logic mode", async ({ page }) => {
    await selectBoundEntity(page);

    await page
      .locator('[data-testid="hierarchy-inspect-runtime-btn"]')
      .click();

    await expectLogicMode(page);
  });

  /**
   * GIVEN the bound entity selected
   * WHEN its "Open Logic" button is clicked
   * THEN the editor switches to logic mode.
   */
  test("Open Bound Logic button switches to logic mode", async ({ page }) => {
    await selectBoundEntity(page);

    await page
      .locator(`[data-testid="hierarchy-open-logic-btn-${BOUND_ENTITY_ID}"]`)
      .click();

    await expectLogicMode(page);
  });
});
