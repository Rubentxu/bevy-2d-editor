/**
 * TASK-551 — focus after mode switches + consistent Escape in Logic.
 *
 * Audit 2 evidence (/tmp/ux-audit-2/observations.log): after every
 * mode switch the focus fell to <body> (scene→logic T3, logic→scene
 * via Back T3, scene→code T4), Escape in Logic with a node selected
 * left the node inspector untouched (PB, shots 32→33), and the
 * Welcome overlay opened with focus on <body> (W). Dialogs already
 * restore/manage focus (palette T7, unsaved-code dialog T4); mode
 * transitions did not.
 *
 * Contract under test:
 *  - each mode switch lands focus on that mode's document tab
 *    (task27-doc-tab-<mode>), a persistent named tab stop whose
 *    accessible name announces the mode just entered;
 *  - focus is never stolen from a modal dialog that owns it
 *    (TASK-147 guard pattern) — switching mode behind the open
 *    command palette leaves the palette input focused;
 *  - Escape in Logic deselects the node like Escape in Scene
 *    deselects the entity (same pane-click deselection setters);
 *  - WelcomeOverlay opens with managed focus on its close button.
 *
 * Config: playwright.task551.config.ts (port 53151).
 */
import { expect, Page, test } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

const WASM_LOAD_TIMEOUT = 120_000;

type ActiveInfo = { tag: string; testId: string | null };

async function activeInfo(page: Page): Promise<ActiveInfo> {
  return page.evaluate(() => {
    const el = document.activeElement as HTMLElement | null;
    return {
      tag: el?.tagName ?? "NONE",
      testId: el?.getAttribute("data-testid") ?? null,
    };
  });
}

async function bootScene(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.evaluate(async () => {
    const w = window as any;
    try {
      await w.__editorTest__.load_project();
    } catch {
      w.__editorTest__.load_scene_json(
        JSON.stringify({
          version: "0.1",
          scene_id: "default",
          name: "Default Scene",
          entities: [],
        }),
      );
      await w.__editorTest__.save_scene("default");
      await w.__editorTest__.load_project();
    }
  });
  await page.waitForTimeout(600);
  await expect(
    page.locator('[data-testid="mode-context-bar-mode"]'),
  ).toContainText("Scene", { timeout: 10_000 });
}

const modeLabel = (page: Page) =>
  page.locator('[data-testid="mode-context-bar-mode"]');

async function expectFocusOnTab(
  page: Page,
  mode: string,
  accessibleName: string,
): Promise<void> {
  const testId = `task27-doc-tab-${mode}`;
  await expect
    .poll(async () => (await activeInfo(page)).testId, { timeout: 10_000 })
    .toBe(testId);
  expect((await activeInfo(page)).tag).toBe("BUTTON");
  await expect(page.locator(`[data-testid="${testId}"]`)).toHaveAccessibleName(
    accessibleName,
  );
}

async function openToolsMenuItem(page: Page, itemName: string): Promise<void> {
  await page.locator('[data-testid="menu-tools"] .menu-trigger').click();
  await page.getByRole("menuitem", { name: itemName }).click();
}

test.describe("TASK-551 mode-switch focus + logic Escape", () => {
  test("every mode switch lands focus on the entered mode's named document tab", async ({
    page,
  }) => {
    await bootScene(page);

    // Scene → Logic via the Tools menu (audit T3 journey): the menu
    // item unmounts on select, which used to strand focus on <body>.
    await openToolsMenuItem(page, "Logic Editor");
    await expect(modeLabel(page)).toContainText("Logic", {
      timeout: 10_000,
    });
    await expectFocusOnTab(page, "logic", "Logic");

    // Logic → Scene via the context-bar Back button (audit T3):
    // Back unmounts in Scene mode.
    await page.locator('[data-testid="mode-context-bar-back-btn"]').click();
    await expect(modeLabel(page)).toContainText("Scene", {
      timeout: 10_000,
    });
    await expectFocusOnTab(page, "scene", "Scene");

    // Scene → Code via the Tools menu (audit T4 journey).
    await openToolsMenuItem(page, "Code Editor");
    await expect(modeLabel(page)).toContainText("Code", { timeout: 10_000 });
    await expectFocusOnTab(page, "code", "Code");

    // Code → Scene via the document tab.
    await page.locator('[data-testid="task27-doc-tab-scene"]').click();
    await expect(modeLabel(page)).toContainText("Scene", {
      timeout: 10_000,
    });
    await expectFocusOnTab(page, "scene", "Scene");
  });

  test("mode switch behind an open modal dialog never steals its focus", async ({
    page,
  }) => {
    await bootScene(page);

    await page.locator('[data-testid="menubar-search-btn"]').click();
    const input = page.locator('[data-testid="command-palette-input"]');
    await expect(input).toBeVisible({ timeout: 10_000 });
    await expect
      .poll(async () => (await activeInfo(page)).testId, {
        timeout: 10_000,
      })
      .toBe("command-palette-input");

    // Switch mode through the same guarded bridge every UI switch
    // uses; the modal owns focus, so the mode-focus landing must
    // stay out of the way (TASK-147 guard).
    await page.evaluate(() => (window as any).__setEditorMode?.("logic"));
    await expect(modeLabel(page)).toContainText("Logic", {
      timeout: 10_000,
    });
    await expect
      .poll(async () => (await activeInfo(page)).testId, {
        timeout: 10_000,
      })
      .toBe("command-palette-input");

    // Closing the palette still restores focus to its opener.
    await page.keyboard.press("Escape");
    await expect
      .poll(async () => (await activeInfo(page)).testId, {
        timeout: 10_000,
      })
      .toBe("menubar-search-btn");
  });

  test("Escape in Logic deselects the selected node (audit PB)", async ({
    page,
  }) => {
    await bootScene(page);
    await openToolsMenuItem(page, "Logic Editor");
    await expect(modeLabel(page)).toContainText("Logic", {
      timeout: 10_000,
    });

    await page.getByRole("button", { name: "Start from blank graph" }).click();
    const paletteItem = page
      .locator('[data-testid^="logic-palette-item-"]')
      .first();
    await expect(paletteItem).toBeVisible({ timeout: 15_000 });
    await paletteItem.click();

    // Adding from the palette selects the node and opens its
    // inspector (TASK-67) — the pre-Escape state the audit saw kept.
    await expect(
      page.locator('[data-testid="logic-node-inspector"]'),
    ).toBeVisible({
      timeout: 10_000,
    });

    await page.keyboard.press("Escape");

    await expect(
      page.locator('[data-testid="logic-node-inspector-empty"]'),
    ).toBeVisible({ timeout: 10_000 });
    await expect(
      page.locator('[data-testid="logic-node-inspector"]'),
    ).toBeHidden({ timeout: 10_000 });
  });

  test("Escape in Scene still deselects the entity (parity pin)", async ({
    page,
  }) => {
    await bootScene(page);
    await page.evaluate(() => {
      (window as any).__editorTest__.load_scene_json(
        JSON.stringify({
          version: "0.1",
          scene_id: "task551-escape",
          name: "Task551 Escape",
          entities: [
            {
              id: "t551-hero",
              name: "Hero551",
              components: [
                { type_id: "editor.Name", values: { name: "Hero551" } },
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
    });
    const row = page.locator('[data-testid="hierarchy-entity-t551-hero"]');
    await expect(row).toBeVisible({ timeout: 10_000 });
    await row.click();
    await expect(
      page.locator('[data-testid="entity-name-t551-hero"]'),
    ).toBeVisible({ timeout: 10_000 });

    await page.keyboard.press("Escape");

    await expect(page.getByText("No entity selected")).toBeVisible({
      timeout: 10_000,
    });
  });

  test("Welcome opens with managed focus on its close button (audit W)", async ({
    page,
  }) => {
    // No skip-welcome: a fresh test context has no persisted
    // dismissal, so the overlay hydrates and shows.
    await page.goto("/");
    const overlay = page.locator('[data-testid="welcome-overlay"]');
    await expect(overlay).toBeVisible({ timeout: WASM_LOAD_TIMEOUT });

    await expect
      .poll(async () => (await activeInfo(page)).testId, {
        timeout: 10_000,
      })
      .toBe("welcome-close-btn");
    await expect(
      page.locator('[data-testid="welcome-close-btn"]'),
    ).toHaveAccessibleName("Close welcome and don't show again");
  });
});
