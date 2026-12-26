import { test, expect, type Page } from "@playwright/test";
import { join } from "node:path";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task362-play-preview-banner (TASK-362) — entering Play empties
 * Outline/Properties and hides the bottom Tools dock with no mode
 * label (audit 33-play.png). While previewing, a persistent banner
 * must say it is a preview, name the hidden panels and how to exit
 * (with its own exit action, `play-preview-exit`, wired to the same
 * handler as Stop). Leaving via the banner AND via Stop must each
 * restore the pre-Play panels, dock and selection.
 *
 * Scenario seeded through the bridge (test setup only); entering
 * and leaving Play are the real user path (mode-context-bar
 * Play/Stop buttons and the banner's own exit button).
 *
 * Config: playwright.task362.config.ts (port 53162).
 * Screenshot of the preview state: $TMPDIR/task362-play-preview.png
 */

const WASM_LOAD_TIMEOUT = 120_000;
const ENTITY_ID = "t362-hero";
const SCREENSHOT_PATH = join(
  process.env.TMPDIR ?? "/tmp",
  "task362-play-preview.png",
);

async function boot(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.waitForFunction(
    () =>
      typeof (window as any).__editorTest__.load_scene_json === "function" &&
      typeof (window as any).__editorTest__.enter_play_mode === "function" &&
      typeof (window as any).__editorTest__.exit_play_mode === "function",
    undefined,
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.waitForTimeout(1000);
}

async function seedAndSelectHero(page: Page): Promise<void> {
  await page.evaluate((entityId) => {
    (window as any).__editorTest__.load_scene_json(
      JSON.stringify({
        version: "0.1",
        scene_id: "task362-play-preview",
        name: "Task362 Play Preview",
        entities: [
          {
            id: entityId,
            name: "PreviewHero",
            components: [
              { type_id: "editor.Name", values: { name: "PreviewHero" } },
              {
                type_id: "editor.Transform2D",
                values: {
                  translation: { x: 10, y: 0 },
                  rotation: 0,
                  scale: { x: 1, y: 1 },
                },
              },
            ],
          },
        ],
      }),
    );
  }, ENTITY_ID);
  const row = page.locator(`[data-testid="hierarchy-entity-${ENTITY_ID}"]`);
  await expect(row).toBeVisible({ timeout: 10_000 });
  await row.click();
  await expect(row).toHaveAttribute("aria-selected", "true");
}

/** Pre-Play editing state that exit must restore verbatim. */
async function expectEditingStateRestored(page: Page): Promise<void> {
  await expect(
    page.locator('[data-testid="play-preview-banner"]'),
  ).toHaveCount(0);
  await expect(
    page.locator('[data-testid="mode-context-bar-mode"]'),
  ).toContainText("Scene");
  const row = page.locator(`[data-testid="hierarchy-entity-${ENTITY_ID}"]`);
  await expect(row).toBeVisible({ timeout: 10_000 });
  await expect(row).toHaveAttribute("aria-selected", "true");
  const field = page.locator('[data-testid="field-translation-x"]');
  await expect(field).toBeVisible({ timeout: 10_000 });
  await expect(field).toHaveValue("10");
  await expect(page.locator('[data-testid="dock-bottom"]')).toBeVisible({
    timeout: 10_000,
  });
}

async function expectPreviewBannerVisibleInViewport(page: Page): Promise<void> {
  const banner = page.locator('[data-testid="play-preview-banner"]');
  await expect(banner).toBeVisible({ timeout: 10_000 });
  await expect(banner).toContainText("Preview mode");
  await expect(banner).toContainText("Outline");
  await expect(banner).toContainText("Properties");
  await expect(banner).toContainText("Tools");
  await expect(banner).toContainText("Stop");
  await expect(
    page.locator('[data-testid="play-preview-exit"]'),
  ).toBeVisible();
  await expect(
    page.locator('[data-testid="mode-context-bar-mode"]'),
  ).toContainText("Play");

  const viewport = page.viewportSize();
  expect(viewport).not.toBeNull();
  const box = await banner.boundingBox();
  expect(box).not.toBeNull();
  // eslint-disable-next-line no-console
  console.log(
    `TASK362[banner-box] ${JSON.stringify(box)} viewport=${viewport!.width}x${viewport!.height}`,
  );
  expect(box!.x).toBeGreaterThanOrEqual(0);
  expect(box!.y).toBeGreaterThanOrEqual(0);
  expect(box!.x + box!.width).toBeLessThanOrEqual(viewport!.width);
  expect(box!.y + box!.height).toBeLessThanOrEqual(viewport!.height);
  expect(box!.width).toBeGreaterThan(0);
  expect(box!.height).toBeGreaterThan(0);

  // The hidden panels really are hidden/empty while previewing.
  await expect(
    page.locator(`[data-testid="hierarchy-entity-${ENTITY_ID}"]`),
  ).toHaveCount(0);
  await expect(
    page.locator('[data-testid="field-translation-x"]'),
  ).toHaveCount(0);
  await expect(page.locator('[data-testid="dock-bottom"]')).toHaveCount(0);
}

test.describe("TASK-362 play preview banner", () => {
  test("banner labels preview in Play and both exits restore editing state", async ({
    page,
  }) => {
    await boot(page);
    await seedAndSelectHero(page);

    // Editing state before Play: no banner, panels populated.
    await expect(
      page.locator('[data-testid="play-preview-banner"]'),
    ).toHaveCount(0);
    await expect(page.locator('[data-testid="dock-bottom"]')).toBeVisible();

    // Enter Play through the real menubar Play button (TASK-553:
    // the single primary Play; the mode-bar duplicate is gone).
    await page.locator('[data-testid="play-btn"]').click();
    await expectPreviewBannerVisibleInViewport(page);
    await page.screenshot({ path: SCREENSHOT_PATH });
    // eslint-disable-next-line no-console
    console.log(`TASK362[screenshot] ${SCREENSHOT_PATH}`);

    // Exit via the banner's own action (same handler as Stop).
    await page.locator('[data-testid="play-preview-exit"]').click();
    await expectEditingStateRestored(page);

    // Enter Play again and exit via the menubar Stop button.
    await page.locator('[data-testid="play-btn"]').click();
    await expectPreviewBannerVisibleInViewport(page);
    await page.locator('[data-testid="stop-btn"]').click();
    await expectEditingStateRestored(page);
  });
});
