/**
 * TASK-148 — open the repo's `examples/demo-plataformas` project from
 * the GUI, with no JS bridge driving the load.
 *
 * Both tests walk the exact route a new user walks:
 *   1. `?skip-welcome=1` lands on the editor with the onboarding
 *      banner (WelcomeOverlay mutual exclusion, spec S5).
 *   2. A real click on a visible GUI control —
 *      "Open Demo-Plataformas" in the banner, or File →
 *      "Open Demo-Plataformas Example" — triggers the production
 *      `handleOpenSample` → `mountSample` → `load_project` sequence.
 *
 * No `load_scene_json`, no `__loadSampleProject`, no OPFS seeding
 * from the test: if the scene appears in the Hierarchy panel, the
 * GUI route did the work. Screenshots are evidence captures written
 * to `/tmp/ux-fix-148/` (TASK-148 acceptance #2) and inspected by a
 * human/agent after the run.
 *
 * @full — needs the WASM engine and the dev-server `/examples/` route.
 */

import { test, expect, type Page } from "@playwright/test";
import { mkdirSync } from "node:fs";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

const SCREENSHOT_DIR = "/tmp/ux-fix-148";
const LOAD_TIMEOUT = 30_000;
const DEMO_ENTITY_NAMES = ["Player", "Ground", "Platform", "Coin", "Goal"];

/** The demo scene (5 entities) is loaded in the Hierarchy panel. */
async function expectDemoSceneLoaded(page: Page): Promise<void> {
  const panel = page.locator('[data-testid="hierarchy-panel"]');
  await expect(panel).toBeVisible({ timeout: LOAD_TIMEOUT });
  for (const name of DEMO_ENTITY_NAMES) {
    await expect(panel).toContainText(name, { timeout: LOAD_TIMEOUT });
  }
  // Entity rows (excluding the inline rename inputs, which share the
  // `hierarchy-entity-` testid prefix).
  const rows = page.locator(
    '[data-testid^="hierarchy-entity-"]:not([data-testid^="hierarchy-entity-input-"])',
  );
  await expect(rows).toHaveCount(DEMO_ENTITY_NAMES.length, {
    timeout: LOAD_TIMEOUT,
  });
}

/**
 * Wait for the status bar poll to catch up with the loaded document,
 * let the preview paint the sprite textures, then capture.
 *
 * The demo's entities span y=-55..-240 around the default camera
 * centred on the origin, so at 1280×720 Player/Ground/Goal fall
 * outside the canvas bitmap (the DOM zoom only scales the bitmap —
 * it cannot reveal world the preview camera never rendered). The
 * tests therefore run at 1600×1000, where the taller canvas frames
 * the whole level at 100% like a user on a larger monitor would see.
 */
async function frameSceneAndCapture(
  page: Page,
  fileName: string,
): Promise<void> {
  mkdirSync(SCREENSHOT_DIR, { recursive: true });
  await expect(page.getByText("5 entities")).toBeVisible({
    timeout: LOAD_TIMEOUT,
  });
  await page.waitForTimeout(1_000);
  await page.screenshot({
    path: `${SCREENSHOT_DIR}/${fileName}`,
    fullPage: true,
  });
}

test.describe(
  "TASK-148 open demo-plataformas from the GUI",
  { tag: ["@full"] },
  () => {
    test("onboarding banner button opens the demo (5 entities, sprites)", async ({
      page,
    }) => {
      await page.setViewportSize({ width: 1600, height: 1000 });
      await page.goto("/?skip-welcome=1");
      await waitForEditorReady(page);

      // The route a new user sees on first run (banner, not overlay,
      // because skip-welcome=1 applies the S5 mutual exclusion).
      const openDemoBtn = page.locator(
        '[data-testid="onboarding-open-demo-btn"]',
      );
      await expect(openDemoBtn).toBeVisible({ timeout: LOAD_TIMEOUT });
      await expect(openDemoBtn).toContainText("Demo-Plataformas");

      await openDemoBtn.click();

      await expectDemoSceneLoaded(page);
      await frameSceneAndCapture(page, "demo-plataformas-banner.png");
    });

    test("File menu entry opens the demo (5 entities, sprites)", async ({
      page,
    }) => {
      await page.setViewportSize({ width: 1600, height: 1000 });
      await page.goto("/?skip-welcome=1");
      await waitForEditorReady(page);

      await page.locator('[data-testid="menu-file"] .menu-trigger').click();
      const menuItem = page.locator(
        '[data-testid="open-demo-plataformas-btn"]',
      );
      await expect(menuItem).toBeVisible({ timeout: LOAD_TIMEOUT });
      await menuItem.click();

      await expectDemoSceneLoaded(page);
      await frameSceneAndCapture(page, "demo-plataformas-file-menu.png");
    });
  },
);
