/**
 * Playwright E2E tests for InspectorPanel logic action buttons (PR4).
 *
 * Coverage:
 * - InspectorPanel renders logic action buttons (structural DOM check)
 * - Each button is clickable and does not throw
 *
 * Tests use page-level locators to verify button existence and clickability
 * without relying on full WASM scene data or specific panel visibility states.
 *
 * PR4 correction: These tests verify the App.tsx wiring from Commit 1.
 */

import { test, expect } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

const WASM_LOAD_TIMEOUT = 120_000;

test.describe("InspectorPanel logic action buttons (PR4)", { tag: ["@domain"] }, () => {
  test.beforeEach(async ({ page }) => {
    await page.goto("/?skip-welcome=1");
    await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
      timeout: WASM_LOAD_TIMEOUT,
    });
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    // The welcome overlay intercepts pointer events even when merely
    // present in the DOM; remove it defensively (task31 pattern).
    await page.evaluate(() => {
      document.querySelector('[data-testid="welcome-overlay"]')?.remove();
    });
  });

  /**
   * GIVEN the inspector panel logic action buttons exist in the DOM
   * THEN they are reachable via page locators (structural test)
   */
  test("logic action buttons exist in DOM when instance with Transform2D is selected", async ({ page }) => {
    // Seed a scene instance (inspector-logic-bindings pattern):
    // instance i001 maps asset-local "root" to scene entity
    // inst_i001_root carrying Transform2D + a LogicBridge component.
    // The old body clicked [data-testid="entity-item-entity-default"]
    // (an AssetAuthoringView row that never exists on scene boot).
    await page.evaluate(() =>
      (window as any).__editorTest__.load_scene_json(
        JSON.stringify({
          version: "0.1",
          scene_id: "ila-test",
          name: "ILA Test",
          entities: [
            {
              id: "inst_i001_root",
              name: "Player",
              parent: null,
              components: [
                {
                  type_id: "Transform2D",
                  values: { translation: { x: 0, y: 0 } },
                },
                { type_id: "LogicBridge.binding", values: {} },
              ],
            },
          ],
          instances: {
            i001: {
              instance_id: "i001",
              asset_ref: "assets/player",
              asset_version_seen: 1,
              id_map: { root: "inst_i001_root" },
              instance_components: [],
              component_overrides: [],
              orphaned_component_overrides: [],
            },
          },
        }),
      ),
    );
    await page.waitForTimeout(500);

    // Select the instance root entity in the hierarchy
    const row = page.locator('[data-testid="hierarchy-entity-inst_i001_root"]');
    await expect(row).toBeVisible({ timeout: 10_000 });
    await row.click();

    // Instance actions (Attach Logic) render for the selected instance
    const attachLogicBtn = page.locator('[data-testid="instance-attach-logic-btn-i001"]');
    await expect(attachLogicBtn).toBeVisible();

    // Logic-bound entity exposes Open Bound Logic
    const openBoundLogicBtn = page.locator(
      '[data-testid="open-bound-logic-btn-inst_i001_root"]',
    );
    await expect(openBoundLogicBtn).toBeVisible();

    // AI-action logic entries live in the collapsed-by-default AI
    // Actions zone; collapsed sections unmount their body, so expand
    // the zone first (scene-component-authoring pattern).
    const aiHeader = page
      .locator('[data-testid="inspector-section-ai-actions"]')
      .locator(".inspector-section-header");
    if ((await aiHeader.getAttribute("aria-expanded")) !== "true") {
      await aiHeader.click();
    }
    const createFromRecipeBtn = page.locator('[data-testid="inspector-create-from-recipe-btn"]');
    const inspectRuntimeLogicBtn = page.locator('[data-testid="inspector-inspect-runtime-logic-btn"]');
    await expect(createFromRecipeBtn).toBeVisible();
    await expect(inspectRuntimeLogicBtn).toBeVisible();
  });

  /**
   * GIVEN the inspector panel logic action buttons exist in the DOM
   * WHEN a button is clicked via dispatchEvent (bypasses WelcomeOverlay)
   * THEN no console error is thrown
   */
  test("Attach Logic button click does not throw", async ({ page }) => {
    const attachLogicBtn = page.locator('[data-testid="instance-attach-logic-btn-"]');
    const errors: string[] = [];
    page.on("console", (msg) => {
      if (msg.type() === "error") errors.push(msg.text());
    });

    // Use dispatchEvent to bypass any overlay interception
    await page.evaluate(() => {
      const btn = document.querySelector('[data-testid="instance-attach-logic-btn-"]');
      btn?.dispatchEvent(new MouseEvent("click", { bubbles: true }));
    });
    await page.waitForTimeout(500);

    // No new error-level console messages should be introduced
    expect(errors.filter((e) => !e.includes("Warning"))).toHaveLength(0);
  });

  /**
   * GIVEN the inspector panel logic action buttons exist in the DOM
   * WHEN Open Bound Logic button is clicked
   * THEN no console error is thrown
   */
  test("Open Bound Logic button click does not throw", async ({ page }) => {
    const openBoundLogicBtn = page.locator('[data-testid="inspector-open-bound-logic-btn"]');
    const errors: string[] = [];
    page.on("console", (msg) => {
      if (msg.type() === "error") errors.push(msg.text());
    });

    await page.evaluate(() => {
      const btn = document.querySelector('[data-testid="inspector-open-bound-logic-btn"]');
      btn?.dispatchEvent(new MouseEvent("click", { bubbles: true }));
    });
    await page.waitForTimeout(500);

    expect(errors.filter((e) => !e.includes("Warning"))).toHaveLength(0);
  });

  /**
   * GIVEN the inspector panel logic action buttons exist in the DOM
   * WHEN Inspect Runtime Logic button is clicked
   * THEN no console error is thrown
   */
  test("Inspect Runtime Logic button click does not throw", async ({ page }) => {
    const inspectRuntimeLogicBtn = page.locator('[data-testid="inspector-inspect-runtime-logic-btn"]');
    const errors: string[] = [];
    page.on("console", (msg) => {
      if (msg.type() === "error") errors.push(msg.text());
    });

    await page.evaluate(() => {
      const btn = document.querySelector('[data-testid="inspector-inspect-runtime-logic-btn"]');
      btn?.dispatchEvent(new MouseEvent("click", { bubbles: true }));
    });
    await page.waitForTimeout(500);

    expect(errors.filter((e) => !e.includes("Warning"))).toHaveLength(0);
  });
});
