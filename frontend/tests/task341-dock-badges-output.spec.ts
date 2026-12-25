import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * TASK-341 — dock badges are live counts from the same source each
 * panel renders, and Output is the durable home of session output.
 *
 * Journey (real GUI + bridge seeding patterns from TASK-68/84):
 *  1. Output starts with its honest empty state.
 *  2. A ghost Sprite2D (asset never imported) makes the Problems badge
 *     appear BEFORE the tab is opened, and the opened panel lists the
 *     same issues the badge counts.
 *  3. A pending ChangeSet submitted through the bridge makes the
 *     Workbench badge appear, matching the pending cards.
 *  4. Saving through the File menu raises the save toast — and the
 *     same outcome is retained in Output.
 *
 * Screenshots land in $TASK341_SCREENSHOT_DIR when set (verification
 * runs point it at $TMPDIR); unset in normal suite runs.
 */

const WASM_LOAD_TIMEOUT = 120_000;
const GHOST_ASSET = "t341-ghost.png";
const SAVE_NAME = "Task341 Output Scene";

async function bootToEditor(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await expect(
    page.locator('[data-testid="bottom-dock-tab-problems"]'),
  ).toBeVisible({ timeout: 30_000 });
}

async function maybeScreenshot(page: Page, name: string): Promise<void> {
  const dir = process.env.TASK341_SCREENSHOT_DIR;
  if (dir) await page.screenshot({ path: `${dir}/${name}` });
}

async function badgeCount(page: Page, tab: string): Promise<number> {
  const text = await page
    .locator(`[data-testid="bottom-dock-badge-${tab}"]`)
    .textContent()
    .catch(() => null);
  return text === null ? 0 : Number.parseInt(text, 10) || 0;
}

test.describe("TASK-341 dock badges and Output", { tag: ["@full"] }, () => {
  test("Problems/Workbench badges count what their panels show; Output retains session outcomes", async ({
    page,
  }) => {
    test.setTimeout(600_000);

    await bootToEditor(page);

    // 1) Output honest empty state (no fake history, no placeholder).
    await page.locator('[data-testid="bottom-dock-tab-output"]').click();
    const outputPanel = page.locator(
      '[data-testid="bottom-tabpanel-output"]',
    );
    await expect(outputPanel).toBeVisible({ timeout: 30_000 });
    await expect(outputPanel).toContainText("No session operations yet", {
      timeout: 30_000,
    });
    await expect(
      page.locator('[data-testid="session-output-entry"]'),
    ).toHaveCount(0);
    // Tabs without a natural count render no badge (no fake 0).
    await expect(
      page.locator('[data-testid="bottom-dock-badge-console"]'),
    ).toHaveCount(0);
    await expect(
      page.locator('[data-testid="bottom-dock-badge-output"]'),
    ).toHaveCount(0);

    // 2) Ghost sprite -> Problems badge before the tab is opened.
    await page.evaluate(
      (scene) => (window as any).__editorTest__.load_scene_json(JSON.stringify(scene)),
      {
        version: "0.1",
        scene_id: "t341-scene",
        name: "t341-scene",
        entities: [
          {
            id: "t341-ghost",
            name: "Ghost",
            components: [
              { type_id: "editor.Name", values: { name: "Ghost" } },
              {
                type_id: "editor.Transform2D",
                values: {
                  translation: { x: 0, y: -150 },
                  rotation: 0,
                  scale: { x: 1, y: 1 },
                },
              },
              {
                type_id: "editor.Sprite2D",
                values: {
                  asset: GHOST_ASSET,
                  color: { r: 1, g: 1, b: 1, a: 1 },
                  anchor: "Center",
                },
              },
            ],
          },
        ],
      },
    );

    await expect
      .poll(async () => badgeCount(page, "problems"), {
        timeout: 60_000,
        message: "Problems badge appears for the ghost sprite",
      })
      .toBeGreaterThanOrEqual(1);
    await maybeScreenshot(page, "task341-problems-badge.png");

    // The opened panel lists the same issues the badge counts.
    await page.locator('[data-testid="bottom-dock-tab-problems"]').click();
    const problemsPanel = page.locator(
      '[data-testid="bottom-tabpanel-problems"]',
    );
    await expect(problemsPanel).toContainText("sprite_image_not_found", {
      timeout: 30_000,
    });
    await expect(problemsPanel).toContainText(GHOST_ASSET);
    await expect
      .poll(
        async () => {
          const listed = await problemsPanel.locator("li").count();
          const badge = await badgeCount(page, "problems");
          return badge === listed && listed >= 1 ? listed : -1;
        },
        { timeout: 30_000, message: "badge equals listed problems" },
      )
      .toBeGreaterThanOrEqual(1);

    // 3) Pending ChangeSet -> Workbench badge matches the pending cards.
    await page.evaluate(() => {
      (window as any).__editorTest__.submit_pending_change_set(
        JSON.stringify({
          id: "t341-pending",
          origin: "Human",
          actor: "user",
          rationale: "TASK-341 badge check",
          ops: [
            {
              type: "CreateEntity",
              id: "t341-created",
              name: "Created",
              components: [
                { type_id: "editor.Name", values: { name: "Created" } },
              ],
            },
          ],
          submitted_at_ms: Date.now(),
        }),
      );
    });

    await expect
      .poll(async () => badgeCount(page, "workbench"), {
        timeout: 60_000,
        message: "Workbench badge appears for the pending ChangeSet",
      })
      .toBeGreaterThanOrEqual(1);

    await page.locator('[data-testid="bottom-dock-tab-workbench"]').click();
    await expect(
      page.locator('[data-change-set-id="t341-pending"]'),
    ).toBeVisible({ timeout: 30_000 });
    await expect
      .poll(
        async () => {
          const cards = await page
            .locator('[data-testid="change-workbench"] [data-change-set-id]')
            .count();
          const badge = await badgeCount(page, "workbench");
          return badge === cards && cards >= 1 ? cards : -1;
        },
        { timeout: 30_000, message: "badge equals pending cards" },
      )
      .toBeGreaterThanOrEqual(1);
    await maybeScreenshot(page, "task341-workbench-badge.png");

    // 4) Real save through the File menu -> toast AND Output entry.
    await page.locator('[data-testid="menu-file"] .menu-trigger').click();
    await page
      .locator('[data-testid="menu-dropdown"] [data-testid="save-btn"]')
      .click();
    const modal = page.locator('[data-testid="save-scene-modal"]');
    await expect(modal).toBeVisible({ timeout: 30_000 });
    await page.locator('[data-testid="save-scene-name-input"]').fill(SAVE_NAME);
    await page.locator('[data-testid="save-scene-confirm-btn"]').click();
    await expect(modal).toHaveCount(0);
    const toast = page.locator('[data-testid="toast-success"]');
    await expect(toast).toContainText(`Saved scene "${SAVE_NAME}"`, {
      timeout: 30_000,
    });

    await page.locator('[data-testid="bottom-dock-tab-output"]').click();
    const outputEntries = page.locator(
      '[data-testid="session-output-entry"]',
    );
    await expect(outputEntries.first()).toContainText(
      `Saved scene "${SAVE_NAME}"`,
      { timeout: 30_000 },
    );
    await maybeScreenshot(page, "task341-output.png");
  });
});
