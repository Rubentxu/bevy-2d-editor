import { test, expect, type Page } from "@playwright/test";
import { join } from "node:path";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task380-compact-tools-dock (TASK-380) — two final-audit residuals:
 *
 * 1. At 900px wide, opening Tools from the compact tab rail filled
 *    almost the whole window height and replaced the canvas. The
 *    Tools tab now stacks the scene above a bounded dock (persisted
 *    bottom height clamped 100–480px, capped at 45% of the tab area,
 *    mirroring the desktop --dock-bottom-h grid row) whose content
 *    scrolls internally.
 * 2. In Play the banner claimed Outline/Properties were "hidden"
 *    while their (empty) headers stayed visible. The banner now
 *    says the panels show no content — which is what happens — and
 *    only the bottom Tools dock is actually hidden.
 *
 * Config: playwright.task380.config.ts (port 53180).
 * Screenshots: $TMPDIR/task380-tools-900.png, $TMPDIR/task380-play.png
 */

const WASM_LOAD_TIMEOUT = 120_000;
const ENTITY_ID = "t380-hero";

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

test.describe("TASK-380 compact Tools dock height", () => {
  test("Tools dock is bounded, canvas stays visible, content scrolls internally", async ({
    page,
  }) => {
    // Viewport BEFORE navigation (compact-mode pattern): useViewportMode
    // captures window.innerWidth on first render.
    await page.setViewportSize({ width: 900, height: 600 });
    await boot(page);

    await page.locator('[data-testid="dock-compact-tab-tools"]').click();

    const dockWrap = page.locator('[data-testid="dock-compact-tools-dock"]');
    await expect(dockWrap).toBeVisible({ timeout: 10_000 });
    await expect(page.locator('[data-testid="dock-bottom"]')).toBeVisible();

    const viewport = page.viewportSize();
    expect(viewport).not.toBeNull();
    const dockBox = await dockWrap.boundingBox();
    const panelBox = await page
      .locator('[data-testid="dock-compact-panel-tools"]')
      .boundingBox();
    const canvasBox = await page.locator("#bevy-canvas").boundingBox();
    expect(dockBox).not.toBeNull();
    expect(panelBox).not.toBeNull();
    expect(canvasBox).not.toBeNull();
    // eslint-disable-next-line no-console
    console.log(
      `TASK380[tools-box] dock=${JSON.stringify(dockBox)} panel=${JSON.stringify(panelBox)} canvas=${JSON.stringify(canvasBox)} viewport=${viewport!.width}x${viewport!.height}`,
    );
    // Bounded: well under the viewport height, at most 45% of the tab area.
    expect(dockBox!.height).toBeLessThan(viewport!.height);
    expect(dockBox!.height).toBeLessThanOrEqual(panelBox!.height * 0.45 + 2);
    // The canvas stays visible above the dock.
    expect(canvasBox!.height).toBeGreaterThan(0);
    expect(canvasBox!.y + canvasBox!.height).toBeLessThanOrEqual(
      dockBox!.y + 1,
    );

    // Internal scroll: the Gallery tab content overflows the bounded
    // dock, so .bottom-dock-content(overflow:auto) scrolls inside it
    // while the dock box itself does not grow.
    await page.locator('[data-testid="bottom-dock-tab-gallery"]').click();
    await page.waitForTimeout(2500);
    const scroll = await page.evaluate(() => {
      const c = document.querySelector(".bottom-dock-content");
      if (!c) return null;
      return {
        scrollH: c.scrollHeight,
        clientH: c.clientHeight,
        overflowY: getComputedStyle(c).overflowY,
      };
    });
    expect(scroll).not.toBeNull();
    // eslint-disable-next-line no-console
    console.log(`TASK380[gallery-scroll] ${JSON.stringify(scroll)}`);
    expect(scroll!.overflowY).toBe("auto");
    expect(scroll!.scrollH).toBeGreaterThan(scroll!.clientH);
    const dockBoxAfter = await dockWrap.boundingBox();
    expect(dockBoxAfter).not.toBeNull();
    expect(
      Math.abs(dockBoxAfter!.height - dockBox!.height),
    ).toBeLessThanOrEqual(2);

    await page.screenshot({
      path: join(process.env.TMPDIR ?? "/tmp", "task380-tools-900.png"),
    });

    // Back to Scene: the canvas fills the tab again, dock gone.
    await page.locator('[data-testid="dock-compact-tab-scene"]').click();
    await expect(page.locator("#bevy-canvas")).toBeVisible();
    await expect(page.locator('[data-testid="dock-bottom"]')).toHaveCount(0);
  });
});

test.describe("TASK-380 play banner coherence", () => {
  test("banner text matches visible headers; exit restores editing", async ({
    page,
  }) => {
    await page.setViewportSize({ width: 1400, height: 800 });
    await boot(page);

    await page.evaluate((entityId) => {
      (window as any).__editorTest__.load_scene_json(
        JSON.stringify({
          version: "0.1",
          scene_id: "task380-play",
          name: "Task380 Play",
          entities: [
            {
              id: entityId,
              name: "Hero",
              components: [
                { type_id: "editor.Name", values: { name: "Hero" } },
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

    // TASK-553: the single primary Play lives in the menubar.
    await page.locator('[data-testid="play-btn"]').click();

    const bannerText = page.locator('[data-testid="play-preview-banner-text"]');
    await expect(bannerText).toBeVisible({ timeout: 10_000 });
    const text = await bannerText.innerText();
    // eslint-disable-next-line no-console
    console.log(`TASK380[banner] ${text}`);
    expect(text).toContain("show no content");
    expect(text).not.toContain("are hidden");
    expect(text).toContain("Tools dock is hidden");

    // Reality matches the copy: headers stay rendered, bodies empty,
    // bottom Tools dock really gone.
    await expect(
      page.locator('[data-testid="dock-right-outline-header"]'),
    ).toBeVisible();
    await expect(
      page.locator('[data-testid="dock-right-properties-header"]'),
    ).toBeVisible();
    const outlineBodyText = await page
      .locator('[data-testid="dock-right-outline-body"]')
      .innerText();
    expect(outlineBodyText.trim()).toBe("");
    await expect(page.locator('[data-testid="dock-bottom"]')).toHaveCount(0);
    await page.screenshot({
      path: join(process.env.TMPDIR ?? "/tmp", "task380-play.png"),
    });

    // Exit: banner gone, headers/rows/dock back exactly as in editing.
    await page.locator('[data-testid="play-preview-exit"]').click();
    await expect(
      page.locator('[data-testid="play-preview-banner"]'),
    ).toHaveCount(0);
    await expect(row).toBeVisible({ timeout: 10_000 });
    await expect(row).toHaveAttribute("aria-selected", "true");
    await expect(page.locator('[data-testid="dock-bottom"]')).toBeVisible({
      timeout: 10_000,
    });
    await expect(
      page.locator('[data-testid="dock-right-outline-header"]'),
    ).toBeVisible();
  });
});
