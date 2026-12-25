import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * TASK-340 AC2/AC3 — a failed scene-list refresh is a visible error
 * state, never silent stale data.
 *
 * Boot the real editor, seed a scene so a previous list exists, then
 * patch `__editorTest__.list_scenes_extended` (the TASK-329 mirror
 * delegates to the exact bridgeApi binding the app calls) to throw
 * and trigger a refresh via window focus. The AssetNavigator banner
 * must show the cause + stale marker with a Retry affordance, and
 * the StatusBar scene segment must flag the problem. Restoring the
 * binding and pressing Retry clears the error state.
 *
 * Run: npx playwright test tests/task340-scenes-error.spec.ts
 *      --config=playwright.task340.config.ts (port 53189)
 */

const WASM_LOAD_TIMEOUT = 180_000;

async function boot(page: Page): Promise<void> {
  for (let i = 0; i < 2; i++) {
    await page.goto("/?skip-welcome=1");
    await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
      timeout: WASM_LOAD_TIMEOUT,
    });
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  }
  await page.waitForFunction(
    () =>
      typeof (window as any).__editorTest__.load_scene_json === "function" &&
      typeof (window as any).__editorTest__.list_scenes_extended === "function",
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.evaluate(() => {
    (window as any).__editorTest__.load_scene_json(
      JSON.stringify({
        version: "0.1",
        scene_id: "task340-error-scene",
        name: "task340-error-scene",
        entities: [
          {
            id: "e0",
            name: "Entity0",
            components: [
              { type_id: "editor.Name", values: { name: "Entity0" } },
            ],
          },
        ],
      }),
    );
  });
  await page.waitForTimeout(1500);
}

test("TASK-340 scene list refresh failure is visible, retry recovers", async ({
  page,
}) => {
  test.setTimeout(300_000);
  await boot(page);

  // Inject the failure at the exact binding useScenes calls.
  await page.evaluate(() => {
    const bridge = (window as any).__editorTest__;
    bridge.__task340origListScenes = bridge.list_scenes_extended;
    bridge.list_scenes_extended = () => {
      throw new Error("injected list failure (TASK-340)");
    };
  });
  // Focus is one of the event-driven invalidation signals.
  await page.evaluate(() => {
    window.dispatchEvent(new Event("focus"));
  });

  const banner = page.locator('[data-testid="scenes-refresh-error"]');
  await expect(banner).toBeVisible({ timeout: 20_000 });
  await expect(banner).toContainText("injected list failure (TASK-340)");
  await expect(banner).toContainText("(showing previous list)");
  await expect(
    page.locator('[data-testid="status-segment-scene"]'),
  ).toContainText("⚠");

  // Restore the binding and retry from the banner: error clears.
  await page.evaluate(() => {
    const bridge = (window as any).__editorTest__;
    bridge.list_scenes_extended = bridge.__task340origListScenes;
  });
  await page.locator('[data-testid="scenes-refresh-retry"]').click();
  await expect(banner).toBeHidden({ timeout: 20_000 });
});
