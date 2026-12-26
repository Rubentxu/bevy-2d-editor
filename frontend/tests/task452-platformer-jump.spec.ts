/**
 * TASK-452 — in the official demo, holding Space OR ArrowUp in Play
 * elevates the player.
 *
 * Journey (real GUI clicks + real keyboard, no bridge seeding):
 *   1. Open `demo-plataformas` from the File menu.
 *   2. Enter Play; sample the canvas for the player sprite's blue
 *      pixels and record the resting centroid Y (world units, +y up).
 *   3. Hold Space: the centroid must rise well above rest (jump).
 *   4. Release, let the player land, hold ArrowUp: same rise.
 *
 * The centroid is the observable world state (the document snapshot
 * does not move in Play); taking the max over the hold window makes
 * the check robust to jump timing. Dense sampling matters: a single
 * late sample can miss the apex (~0.9s airtime).
 *
 * @full — needs the WASM engine and the dev-server /examples/ route.
 */

import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

const LOAD_TIMEOUT = 60_000;
/** Minimum elevation (world units) that counts as a jump. */
const JUMP_MIN_RISE = 40;

/** Centroid Y of the player-blue pixels on the Bevy canvas, or null. */
async function playerCentroidY(page: Page): Promise<number | null> {
  const canvas = page.locator("canvas").first();
  const box = await canvas.boundingBox();
  if (!box) return null;
  const shot = await canvas.screenshot();
  return page.evaluate(
    async ({ b64, boxW, boxH }) => {
      const bytes = Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
      const bitmap = await createImageBitmap(
        new Blob([bytes], { type: "image/png" }),
      );
      const c2d = document.createElement("canvas");
      c2d.width = bitmap.width;
      c2d.height = bitmap.height;
      const ctx = c2d.getContext("2d")!;
      ctx.drawImage(bitmap, 0, 0);
      const data = ctx.getImageData(0, 0, bitmap.width, bitmap.height).data;
      const sy = bitmap.height / boxH;
      let sum = 0;
      let n = 0;
      for (let iy = 0; iy < bitmap.height; iy += 2) {
        for (let ix = 0; ix < bitmap.width; ix += 2) {
          const o = (iy * bitmap.width + ix) * 4;
          // Player sheet blue (see task150 palette): (50,120,255).
          if (
            data[o + 2] > 200 &&
            data[o] < 120 &&
            data[o + 1] > 80 &&
            data[o + 1] < 180
          ) {
            sum += boxH / 2 - iy / sy;
            n++;
          }
        }
      }
      return n ? Math.round((sum / n) * 10) / 10 : null;
    },
    { b64: shot.toString("base64"), boxW: box.width, boxH: box.height },
  );
}

/**
 * Hold `key`, sampling the centroid; return the highest observed Y.
 *
 * Fixed pseudo-random waits between samples are deliberate: a
 * constant cadence phase-locks to the jump/land cycle (screenshot
 * latency is a near-multiple of the frame period under SwiftShader)
 * and can sample only landing instants, missing every apex.
 */
const SAMPLE_WAITS_MS = [
  90, 260, 140, 330, 70, 210, 410, 120, 180, 290, 60, 230,
];

async function holdKeyMaxY(page: Page, key: string): Promise<number | null> {
  await page.keyboard.down(key);
  let max: number | null = null;
  for (const wait of SAMPLE_WAITS_MS) {
    const y = await playerCentroidY(page);
    if (y !== null && (max === null || y > max)) max = y;
    await page.waitForTimeout(wait);
  }
  await page.keyboard.up(key);
  return max;
}

test.describe("TASK-452 platformer jump keys", { tag: ["@full"] }, () => {
  test("Space and ArrowUp elevate the player in Play", async ({ page }) => {
    test.setTimeout(600_000);
    await page.setViewportSize({ width: 1600, height: 1000 });
    await page.goto("/?skip-welcome=1");
    await waitForEditorReady(page);

    await page.locator('[data-testid="menu-file"] .menu-trigger').click();
    const openDemoBtn = page.locator(
      '[data-testid="open-demo-plataformas-btn"]',
    );
    await expect(openDemoBtn).toBeVisible({ timeout: LOAD_TIMEOUT });
    await openDemoBtn.click();
    await expect(page.locator('[data-testid="hierarchy-panel"]')).toContainText(
      "Player",
      { timeout: LOAD_TIMEOUT },
    );
    await page.waitForTimeout(1_500);

    await page.locator('[data-testid="play-btn"]').click();
    await expect(page.locator('[data-testid="stop-btn"]')).toBeVisible({
      timeout: 30_000,
    });
    await page.waitForTimeout(3_000);

    const restY = await playerCentroidY(page);
    expect(restY, "player sprite found on canvas at rest").not.toBeNull();

    const spaceMaxY = await holdKeyMaxY(page, "Space");
    expect(
      spaceMaxY,
      `holding Space elevates the player (rest=${restY}, max=${spaceMaxY})`,
    ).toBeGreaterThan(restY! + JUMP_MIN_RISE);

    // Let the player land before the second key.
    await page.waitForTimeout(2_500);
    const restY2 = await playerCentroidY(page);
    expect(
      restY2,
      "player sprite found on canvas after landing",
    ).not.toBeNull();

    const arrowMaxY = await holdKeyMaxY(page, "ArrowUp");
    expect(
      arrowMaxY,
      `holding ArrowUp elevates the player (rest=${restY2}, max=${arrowMaxY})`,
    ).toBeGreaterThan(restY2! + JUMP_MIN_RISE);

    await page.locator('[data-testid="stop-btn"]').click();
    await expect(page.locator('[data-testid="play-btn"]')).toBeVisible({
      timeout: LOAD_TIMEOUT,
    });
  });
});
