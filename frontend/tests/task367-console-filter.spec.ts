import { test, expect, type Page } from "@playwright/test";
import { mkdirSync } from "node:fs";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * TASK-367 — the Console tab opens clean for the user, without
 * contradicting Problems or Output.
 *
 * Journey (real GUI + the post-boot bridge-stub pattern from
 * TASK-343):
 *  1. Clean boot: the default Console view shows no entry at all —
 *     engine INFO/WARN lines (bevy_render et al.), `[bridge]` boot
 *     progress and the former `useLogicGraph: refreshGraph failed:
 *     No logic graph open` errors are gone from the default view
 *     (technical depth is counted in the filter note instead).
 *  2. One click on "Show technical detail" reveals the full capture
 *     (bridge + engine lines present, refreshGraph error absent at
 *     the source); toggling back returns to the clean default.
 *  3. A real user-action failure (forced `save_scene` throw through
 *     the File → Save GUI flow) surfaces as an error toast retained
 *     in Output (TASK-341 channel) — and adds no stray error line
 *     to the default Console view.
 *  4. A validation-load failure is coherent on both surfaces: the
 *     `[useProblems] validation unavailable` warning is visible in
 *     the default Console while Problems shows its error state —
 *     never "No problems found."; restoring the bridge and
 *     remounting clears the error.
 *  5. TASK-341 badge-clipping recheck: the Problems badge for a
 *     ghost sprite renders fully inside its tab button.
 *
 * Screenshots land in $TASK367_SCREENSHOT_DIR when set (default
 * /tmp/task367-shots). Config: playwright.task367.config.ts
 * (port 53167).
 */

const WASM_LOAD_TIMEOUT = 120_000;
const FORCED_SAVE_FAILURE = "TASK-367 forced save failure";
const FORCED_VALIDATION_FAILURE = "TASK-367 forced validation failure";
const GHOST_ASSET = "t367-ghost.png";

const T0 = Date.now();
function log367(name: string, data: unknown): void {
  // eslint-disable-next-line no-console
  console.log(
    `TASK367[${((Date.now() - T0) / 1000).toFixed(1)}s:${name}] ` +
      JSON.stringify(data),
  );
}

async function maybeScreenshot(page: Page, name: string): Promise<void> {
  const dir = process.env.TASK367_SCREENSHOT_DIR ?? "/tmp/task367-shots";
  mkdirSync(dir, { recursive: true });
  await page.screenshot({ path: `${dir}/${name}` });
}

async function bootToEditor(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await expect(
    page.locator('[data-testid="bottom-dock-tab-console"]'),
  ).toBeVisible({ timeout: 30_000 });
}

async function visibleConsoleMessages(page: Page): Promise<string[]> {
  return page.evaluate(() => {
    const panel = document.querySelector(
      '[data-testid="bottom-tabpanel-console"]',
    );
    if (!panel) return [];
    return [...panel.querySelectorAll('[data-testid="console-entry"]')].map(
      (e) => (e.textContent ?? "").trim(),
    );
  });
}

/** Replace a window bridge binding after boot (live gateway view). */
async function replaceBridge(
  page: Page,
  name: string,
  body: string,
): Promise<void> {
  await page.evaluate(
    ([bridgeName, bridgeBody]) => {
      const w = window as any;
      Object.defineProperty(w, bridgeName, {
        configurable: true,
        value: new Function(bridgeBody),
      });
    },
    [name, body],
  );
}

async function captureBridge(page: Page, name: string): Promise<void> {
  const kind = await page.evaluate((bridgeName) => {
    const w = window as any;
    const real = w[bridgeName];
    w[`__task367Real_${bridgeName}`] = real;
    return typeof real;
  }, name);
  expect(kind).toBe("function");
}

async function restoreBridge(page: Page, name: string): Promise<void> {
  await page.evaluate((bridgeName) => {
    const w = window as any;
    Object.defineProperty(w, bridgeName, {
      configurable: true,
      value: w[`__task367Real_${bridgeName}`],
    });
  }, name);
}

test.describe("TASK-367 console default view", { tag: ["@full"] }, () => {
  test("clean boot default, technical detail one click away, session/validation errors reflected honestly", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await bootToEditor(page);
    // Let every boot line settle before judging the default view.
    await page.waitForTimeout(3000);

    // 1) Clean boot — default view shows nothing, note counts hidden.
    const consolePanel = page.locator(
      '[data-testid="bottom-tabpanel-console"]',
    );
    await expect(consolePanel).toBeVisible({ timeout: 30_000 });
    const defaultMessages = await visibleConsoleMessages(page);
    const defaultNote =
      (await page
        .locator('[data-testid="console-filter-note"]')
        .textContent()) ?? "";
    log367("default-visible-messages", defaultMessages);
    log367("default-filter-note", defaultNote);
    expect(defaultMessages).toEqual([]);
    expect(defaultNote).toContain("technical");
    expect(defaultNote).toContain("hidden");
    await maybeScreenshot(page, "task367-console-default.png");

    // 2) Technical detail in one click; back with a second click.
    await page.locator('[data-testid="console-show-technical"]').click();
    await expect
      .poll(async () => (await visibleConsoleMessages(page)).length, {
        timeout: 30_000,
        message: "technical lines appear after toggle",
      })
      .toBeGreaterThan(0);
    const technicalMessages = await visibleConsoleMessages(page);
    log367("technical-visible-messages", technicalMessages);
    const joined = technicalMessages.join("\n");
    expect(joined).toContain("[bridge] Loading WASM module...");
    expect(joined).toContain("bevy_render");
    expect(joined).not.toContain("refreshGraph failed");
    expect(joined).not.toContain("No logic graph open");
    const technicalNote =
      (await page
        .locator('[data-testid="console-filter-note"]')
        .textContent()) ?? "";
    expect(technicalNote).toContain("Showing all lines");
    await maybeScreenshot(page, "task367-console-technical.png");

    await page.locator('[data-testid="console-show-technical"]').click();
    await expect
      .poll(async () => (await visibleConsoleMessages(page)).length, {
        timeout: 30_000,
        message: "default view clean again after hiding technical",
      })
      .toBe(0);

    // 3) Real GUI save with a forced bridge failure -> toast + Output.
    await captureBridge(page, "save_scene");
    await replaceBridge(
      page,
      "save_scene",
      `throw new Error(${JSON.stringify(FORCED_SAVE_FAILURE)});`,
    );
    await page.locator('[data-testid="menu-file"] .menu-trigger').click();
    await page
      .locator('[data-testid="menu-dropdown"] [data-testid="save-btn"]')
      .click();
    const modal = page.locator('[data-testid="save-scene-modal"]');
    await expect(modal).toBeVisible({ timeout: 30_000 });
    await page
      .locator('[data-testid="save-scene-name-input"]')
      .fill("Task367 Save Scene");
    await page.locator('[data-testid="save-scene-confirm-btn"]').click();
    await expect(modal).toHaveCount(0);
    const toastError = page.locator('[data-testid="toast-error"]');
    await expect(toastError).toContainText(FORCED_SAVE_FAILURE, {
      timeout: 30_000,
    });
    log367("save-failure-toast", (await toastError.textContent()) ?? "");
    await restoreBridge(page, "save_scene");

    await page.locator('[data-testid="bottom-dock-tab-output"]').click();
    const outputEntries = page.locator(
      '[data-testid="session-output-entry"]',
    );
    await expect(outputEntries.first()).toContainText(FORCED_SAVE_FAILURE, {
      timeout: 30_000,
    });
    log367(
      "output-after-save-failure",
      (await outputEntries.first().textContent()) ?? "",
    );
    await maybeScreenshot(page, "task367-output-reflection.png");

    // The failed save adds no stray default-view console error.
    await page.locator('[data-testid="bottom-dock-tab-console"]').click();
    await expect(consolePanel).toBeVisible({ timeout: 30_000 });
    expect(await visibleConsoleMessages(page)).toEqual([]);

    // 4) Validation-load failure: Problems error state + console warn.
    await captureBridge(page, "get_validation_issues_wasm");
    await replaceBridge(
      page,
      "get_validation_issues_wasm",
      `throw new Error(${JSON.stringify(FORCED_VALIDATION_FAILURE)});`,
    );
    await page.locator('[data-testid="bottom-dock-tab-problems"]').click();
    const problemsPanel = page.locator(
      '[data-testid="bottom-tabpanel-problems"]',
    );
    const problemsError = page.locator('[data-testid="problems-error"]');
    await expect(problemsError).toBeVisible({ timeout: 30_000 });
    await expect(problemsError).toContainText(FORCED_VALIDATION_FAILURE);
    await expect(problemsPanel).not.toContainText("No problems found.");
    log367(
      "problems-error-text",
      (await problemsError.textContent()) ?? "",
    );
    await maybeScreenshot(page, "task367-problems-error.png");

    await page.locator('[data-testid="bottom-dock-tab-console"]').click();
    await expect
      .poll(
        async () =>
          (await visibleConsoleMessages(page)).some((m) =>
            m.includes("[useProblems] validation unavailable"),
          ),
        {
          timeout: 30_000,
          message: "validation failure warning visible in default console",
        },
      )
      .toBe(true);
    log367(
      "console-after-validation-failure",
      await visibleConsoleMessages(page),
    );
    await maybeScreenshot(
      page,
      "task367-console-validation-warn.png",
    );

    // Restore the bridge; remounting Problems clears the error state.
    await restoreBridge(page, "get_validation_issues_wasm");
    await page.locator('[data-testid="bottom-dock-tab-problems"]').click();
    await expect(problemsError).toHaveCount(0, { timeout: 30_000 });
    log367("problems-after-restore", (await problemsPanel.textContent()) ?? "");

    // 5) Ghost sprite -> badge fully inside its tab (TASK-341 recheck).
    await page.evaluate(
      (scene) => (window as any).load_scene_json(JSON.stringify(scene)),
      {
        version: "0.1",
        scene_id: "t367-scene",
        name: "t367-scene",
        entities: [
          {
            id: "t367-ghost",
            name: "Ghost367",
            components: [
              { type_id: "editor.Name", values: { name: "Ghost367" } },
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
    const badge = page.locator(
      '[data-testid="bottom-dock-badge-problems"]',
    );
    await expect(badge).toBeVisible({ timeout: 60_000 });
    const tabBox = await page
      .locator('[data-testid="bottom-dock-tab-problems"]')
      .boundingBox();
    const badgeBox = await badge.boundingBox();
    expect(tabBox).not.toBeNull();
    expect(badgeBox).not.toBeNull();
    if (tabBox && badgeBox) {
      log367("badge-geometry", { tabBox, badgeBox });
      expect(badgeBox.x).toBeGreaterThanOrEqual(tabBox.x);
      expect(badgeBox.x + badgeBox.width).toBeLessThanOrEqual(
        tabBox.x + tabBox.width + 1,
      );
      expect(badgeBox.y).toBeGreaterThanOrEqual(tabBox.y);
      expect(badgeBox.y + badgeBox.height).toBeLessThanOrEqual(
        tabBox.y + tabBox.height + 1,
      );
    }
    await expect(problemsPanel).toContainText("sprite_image_not_found", {
      timeout: 30_000,
    });
    await expect(problemsPanel).toContainText(GHOST_ASSET);
    await maybeScreenshot(page, "task367-problems-badge.png");

    expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);
  });
});
