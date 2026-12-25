/**
 * TASK-161 — real positional sensors (spike TASK-149 decision).
 *
 * Journeys, all through the GUI (no bridge seeding of the scene):
 *  1. Open the demo-plataformas example from the onboarding banner.
 *  2. Logic mode → blank graph → add proximity + collision sensors
 *     from the palette → the Target Tag field is editable (and the
 *     legacy Distance field is gone); writing "  PLAYER  " persists
 *     trimmed via SetNodeField, read back from the active graph.
 *     (Builtin recipes open immutable — the kernel refuses edits with
 *     a visible error, which is why this authors on a user graph.)
 *  3. Back in Scene mode, teleport Player onto Coin via the Inspector
 *     Transform fields (Edit): the Bevy producer fires exactly the
 *     coin collision edge — one `sensor_coin` entry in the logic
 *     activation ring. Teleport Player onto Goal: the proximity edge
 *     `sensor_prox` fires with the builtin 2px-gap threshold intact.
 *  4. Enter Play with the overlap in place: Play runs (stop button),
 *     and the ring does not grow per frame (edge-triggered, no spam).
 *
 * The ring is read through `get_logic_activation_events_wasm`, the
 * same bridge the RuntimePreviewInspector polls (TASK-356 removed the
 * orphan RuntimeCausalityPanel; the inspector is the single causality
 * home and renders this ring as `rpi-activation-events`). Screenshots
 * go to /tmp/ux-fix-161/.
 *
 * @full — needs the WASM engine and the dev-server /examples/ route.
 */

import { test, expect, type Page } from "@playwright/test";
import { mkdirSync } from "node:fs";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

const SCREENSHOT_DIR = "/tmp/ux-fix-161";
const LOAD_TIMEOUT = 60_000;
// Demo entity ids (committed scene file).
const PLAYER_ID = "ent_1797434285395_1b40";
const COIN_POS = { x: "40", y: "-55" };
const GOAL_POS = { x: "320", y: "-192" };

function log161(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK161[${name}] ` + JSON.stringify(data));
}

async function openDemo(page: Page): Promise<void> {
  await page.setViewportSize({ width: 1600, height: 1000 });
  await page.goto("/?skip-welcome=1");
  await waitForEditorReady(page);
  // TASK-360: demo now opens from the File menu (banner removed).
  await page.locator('[data-testid="menu-file"] .menu-trigger').click();
  const openDemoBtn = page.locator('[data-testid="open-demo-plataformas-btn"]');
  await expect(openDemoBtn).toBeVisible({ timeout: LOAD_TIMEOUT });
  await openDemoBtn.click();
  const panel = page.locator('[data-testid="hierarchy-panel"]');
  await expect(panel).toContainText("Player", { timeout: LOAD_TIMEOUT });
  await expect(panel).toContainText("Coin", { timeout: LOAD_TIMEOUT });
  await expect(panel).toContainText("Goal", { timeout: LOAD_TIMEOUT });
  await page.waitForTimeout(1_500);
}

async function ringEntries(page: Page): Promise<Array<{ node_id: string }>> {
  return page.evaluate(() => {
    const raw = (window as any).__editorTest__.get_logic_activation_events_wasm?.();
    const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
    return Array.isArray(parsed) ? parsed : [];
  });
}

async function ringCount(page: Page, nodeId: string): Promise<number> {
  const entries = await ringEntries(page);
  return entries.filter((e) => e.node_id === nodeId).length;
}

async function teleportPlayer(page: Page, pos: { x: string; y: string }): Promise<void> {
  const row = page.locator(`[data-testid="hierarchy-entity-${PLAYER_ID}"]`);
  const xInput = page.locator('[data-testid="field-translation-x"]');
  const yInput = page.locator('[data-testid="field-translation-y"]');
  const dumpSelection = async (label: string) => {
    const dump = await page.evaluate(() => {
      const rowEl = document.querySelector('[data-testid^="hierarchy-entity-ent_1797"]');
      const fieldIds = Array.from(document.querySelectorAll('[data-testid^="field-"]'))
        .slice(0, 24)
        .map((el) => el.getAttribute("data-testid"));
      return {
        rowClass: rowEl?.className ?? null,
        rowText: rowEl?.textContent?.slice(0, 80) ?? null,
        fieldIds,
        selText: Array.from(document.querySelectorAll('[title^="Selected entity"]'))
          .map((el) => el.textContent?.trim())
          .join(" | "),
      };
    });
    log161(label, dump as unknown as Record<string, unknown>);
  };
  // Strategy 1: click the row's left icon area (avoids name-span/badges).
  await row.click({ position: { x: 6, y: 6 } });
  try {
    await expect(xInput).toBeVisible({ timeout: 6_000 });
  } catch {
    await dumpSelection("teleport-select-after-icon-click");
    // Strategy 2: click the visible name text inside the panel.
    await page
      .locator('[data-testid="hierarchy-panel"]')
      .getByText("Player", { exact: true })
      .first()
      .click()
      .catch(() => undefined);
    try {
      await expect(xInput).toBeVisible({ timeout: 6_000 });
    } catch {
      await dumpSelection("teleport-select-after-name-click");
      // Strategy 3: keyboard selection on the focused row.
      await row.focus().catch(() => undefined);
      await page.keyboard.press("Enter");
      await expect(xInput).toBeVisible({ timeout: LOAD_TIMEOUT });
    }
  }
  await xInput.fill(pos.x);
  await xInput.blur();
  await yInput.fill(pos.y);
  await yInput.blur();
  await page.waitForTimeout(800);
}

async function capture(page: Page, fileName: string): Promise<void> {
  mkdirSync(SCREENSHOT_DIR, { recursive: true });
  await page.screenshot({ path: `${SCREENSHOT_DIR}/${fileName}`, fullPage: true });
}

test.describe("TASK-161 positional sensors", { tag: ["@full"] }, () => {
  test("target_tag is editable in the logic editor (proximity sensor)", async ({ page }) => {
    test.setTimeout(600_000);
    await openDemo(page);

    // Real GUI path: the Logic document tab. (The __setEditorMode bridge
    // used by older specs is only a fallback if the tab is absent.)
    const logicTab = page.locator('[data-testid="task27-doc-tab-logic"]');
    if (await logicTab.isVisible().catch(() => false)) {
      await logicTab.click();
    } else {
      await page.waitForFunction(
        () => typeof (window as any).__setEditorMode === "function",
        { timeout: LOAD_TIMEOUT },
      );
      await page.evaluate(() => (window as any).__setEditorMode?.("logic"));
    }
    await page
      .locator('[data-testid="recipe-picker"]')
      .waitFor({ state: "visible", timeout: LOAD_TIMEOUT });
    // Builtin recipes are immutable in the kernel (a SetNodeField on
    // lga_recipe_proximity is refused with a visible error), so author
    // on a blank user graph — the TASK-67 flow — and add both sensors
    // from the palette.
    await page.locator('[data-testid="recipe-blank-btn"]').click();
    await page
      .locator('[data-testid="logic-palette-item-sensor.proximity"]')
      .waitFor({ state: "visible", timeout: LOAD_TIMEOUT });

    const addNodeAndWriteTag = async (
      paletteTestId: string,
      title: string,
      typed: string,
      expectedStored: string,
    ) => {
      const paletteBtn = page.locator(`[data-testid="${paletteTestId}"]`);
      await paletteBtn.focus();
      await expect(paletteBtn).toBeFocused();
      await page.keyboard.press("Enter");
      await expect(page.locator('[data-testid="logic-node-inspector-title"]')).toContainText(
        title,
        { timeout: 15_000 },
      );
      const tagInput = page.locator('[data-testid="logic-node-field-target_tag"]');
      await expect(tagInput).toBeVisible({ timeout: LOAD_TIMEOUT });
      await expect(page.locator('[data-testid="logic-node-field-distance"]')).toHaveCount(0);
      await tagInput.fill(typed);
      await tagInput.blur();
      const readTag = async (): Promise<unknown> =>
        page.evaluate((nodeType: string) => {
          const raw = (window as any).__editorTest__.get_logic_graph?.();
          const graph = typeof raw === "string" ? JSON.parse(raw) : raw;
          const sensor = (graph?.nodes ?? []).find(
            (n: any) => n.node_type_id === nodeType,
          );
          return sensor?.field_values?.target_tag ?? null;
        }, paletteTestId.replace("logic-palette-item-", ""));
      await expect.poll(readTag, { timeout: 20_000 }).toBe(expectedStored);
      log161("target-tag-written", {
        node_type: paletteTestId.replace("logic-palette-item-", ""),
        target_tag: await readTag(),
      });
    };

    await addNodeAndWriteTag(
      "logic-palette-item-sensor.proximity",
      "Proximity",
      "  PLAYER  ",
      "PLAYER",
    );
    await addNodeAndWriteTag(
      "logic-palette-item-sensor.collision",
      "Collision",
      "coin",
      "coin",
    );

    await capture(page, "logic-editor-target-tag.png");
  });

  test("Edit teleport fires coin collision + goal proximity edges; Play does not spam", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    await openDemo(page);
    expect(await ringCount(page, "sensor_coin")).toBe(0);
    expect(await ringCount(page, "sensor_prox")).toBe(0);

    // Edit: Player onto Coin → exactly one sensor_coin edge.
    await teleportPlayer(page, COIN_POS);
    await expect
      .poll(() => ringCount(page, "sensor_coin"), { timeout: LOAD_TIMEOUT })
      .toBeGreaterThanOrEqual(1);
    await page.waitForTimeout(1_500);
    const coinCount = await ringCount(page, "sensor_coin");
    log161("coin-edge", { coinCount });
    expect(coinCount).toBe(1);
    await capture(page, "edit-coin-overlap.png");

    // Edit: Player onto Goal → proximity edge with builtin threshold 2.0.
    await teleportPlayer(page, GOAL_POS);
    await expect
      .poll(() => ringCount(page, "sensor_prox"), { timeout: LOAD_TIMEOUT })
      .toBeGreaterThanOrEqual(1);
    await page.waitForTimeout(1_500);
    const proxCount = await ringCount(page, "sensor_prox");
    log161("goal-proximity-edge", { proxCount });
    expect(proxCount).toBe(1);
    await capture(page, "edit-goal-overlap.png");

    // Play: enters, runs, and the ring stays put (no per-frame spam).
    await page.locator('[data-testid="play-btn"]').click();
    await expect(page.locator('[data-testid="stop-btn"]')).toBeVisible({
      timeout: LOAD_TIMEOUT,
    });
    await page.waitForTimeout(2_500);
    const before = (await ringCount(page, "sensor_coin")) + (await ringCount(page, "sensor_prox"));
    await page.waitForTimeout(1_500);
    const after = (await ringCount(page, "sensor_coin")) + (await ringCount(page, "sensor_prox"));
    log161("play-no-spam", { before, after });
    expect(after).toBe(before);
    await capture(page, "play-running.png");

    await page.locator('[data-testid="stop-btn"]').click();
    await expect(page.locator('[data-testid="play-btn"]')).toBeVisible({
      timeout: LOAD_TIMEOUT,
    });
  });
});
