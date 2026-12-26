/**
 * TASK-546 — Compact (800px) mode: entering Code/Logic must show its
 * own surface without blind steps; leaving back to Scene restores the
 * scene view. Regression at 1280px: surfaces portal over the centre.
 *
 * Bug (UX audit 2, shots 28/38/39): at 800px Tools → Code Editor put
 * the mode bar in CODE but the centre kept showing the scene canvas;
 * the code editor only mounted after blindly clicking the compact
 * Hierarchy tab, because CompactLayout renders only the active tab
 * and CodeEditor/LogicGraphEditor live inside the right dock.
 */
import { expect, test, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

async function openToolsItem(page: Page, testId: string): Promise<void> {
  const trigger = page.locator('[data-testid="menu-tools"] .menu-trigger');
  const dropdown = page.locator(
    '[data-testid="menu-dropdown"][aria-label="Tools menu"]',
  );
  await expect(trigger).toBeVisible({ timeout: 30_000 });
  await expect
    .poll(
      async () => {
        if (await dropdown.isVisible()) return true;
        await trigger.click({ timeout: 5_000 }).catch(() => undefined);
        return dropdown.isVisible();
      },
      { timeout: 30_000 },
    )
    .toBe(true);
  const item = dropdown.locator(`[data-testid="${testId}"]`);
  await expect(item).toBeVisible();
  await item.click();
}

async function expectCompactTab(page: Page, tab: string): Promise<void> {
  await expect(page.locator('[data-testid="dock-layout"]')).toHaveAttribute(
    "data-compact",
    "true",
  );
  await expect(page.locator('[data-testid="dock-layout"]')).toHaveAttribute(
    "data-active-tab",
    tab,
  );
  await expect(
    page.locator(`[data-testid="dock-compact-tab-${tab}"]`),
  ).toHaveAttribute("aria-selected", "true");
}

test.describe("TASK-546 compact 800px: mode switch shows its surface", () => {
  test.beforeEach(async ({ page }) => {
    // Viewport BEFORE navigation (compact-mode.spec pattern):
    // useViewportMode reads innerWidth on first render.
    await page.setViewportSize({ width: 800, height: 600 });
    await page.goto("/?skip-welcome=1");
    await waitForEditorReady(page);
  });

  test("scene → Code (Tools) shows the code editor with no extra click", async ({
    page,
  }) => {
    await expectCompactTab(page, "scene");
    await expect(
      page.locator('[data-testid="canvas-drop-target"]'),
    ).toBeVisible();

    await openToolsItem(page, "menu-item-code-editor");

    // The Hierarchy compact tab is selected for us and the editor is
    // present + visible at real size — not a blind step.
    await expectCompactTab(page, "outline");
    const editor = page.locator('[data-testid="code-editor"]');
    await expect(editor).toBeVisible({ timeout: 30_000 });
    const box = await editor.boundingBox();
    expect(box).not.toBeNull();
    // In-place compact surface at full panel width. (Empty-state
    // height is content-sized — 94px, same as the manual Hierarchy
    // click today; the properties split below stays empty in code
    // mode. Visibility + actionability is the contract here.)
    expect(box!.height).toBeGreaterThan(50);
    expect(box!.width).toBeGreaterThan(300);
    await expect(
      editor.getByRole("button", { name: "+ New File" }),
    ).toBeVisible();
    // The scene canvas panel is no longer the visible surface.
    await expect(
      page.locator('[data-testid="dock-compact-panel-scene"]'),
    ).toHaveCount(0);
  });

  test("Code → Scene (document tab) restores the scene view", async ({
    page,
  }) => {
    await openToolsItem(page, "menu-item-code-editor");
    await expect(
      page.locator('[data-testid="code-editor"]'),
    ).toBeVisible({ timeout: 30_000 });

    await page.locator('[data-testid="task27-doc-tab-scene"]').click();

    await expectCompactTab(page, "scene");
    await expect(
      page.locator('[data-testid="canvas-drop-target"]'),
    ).toBeVisible({ timeout: 30_000 });
    await expect(page.locator('[data-testid="code-editor"]')).toBeHidden();
  });

  test("scene → Logic (Tools) shows the logic surface; back restores scene", async ({
    page,
  }) => {
    await expectCompactTab(page, "scene");

    await openToolsItem(page, "menu-item-logic-editor");

    await expectCompactTab(page, "outline");
    // First logic surface = recipe picker (LogicGraphEditor).
    await expect(page.locator('[data-testid="recipe-picker"]')).toBeVisible({
      timeout: 30_000,
    });
    await expect(
      page.locator('[data-testid="dock-compact-panel-scene"]'),
    ).toHaveCount(0);

    // Back button in the mode context bar (logic → scene).
    await page.locator('[data-testid="mode-context-bar-back-btn"]').click();
    await expectCompactTab(page, "scene");
    await expect(
      page.locator('[data-testid="canvas-drop-target"]'),
    ).toBeVisible({ timeout: 30_000 });
    await expect(page.locator('[data-testid="recipe-picker"]')).toBeHidden();
  });
});

test.describe("TASK-546 desktop 1280px regression: portal surfaces intact", () => {
  test.beforeEach(async ({ page }) => {
    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto("/?skip-welcome=1");
    await waitForEditorReady(page);
  });

  test("scene → Code portals over the centre; back to Scene restores canvas", async ({
    page,
  }) => {
    await expect(page.locator('[data-testid="dock-layout"]')).toHaveAttribute(
      "data-compact",
      "false",
    );

    await openToolsItem(page, "menu-item-code-editor");

    await expect(
      page.locator('[data-testid="code-editor-host"]'),
    ).toBeVisible({ timeout: 30_000 });
    await expect(page.locator('[data-testid="code-editor"]')).toBeVisible();

    await page.locator('[data-testid="task27-doc-tab-scene"]').click();
    await expect(
      page.locator('[data-testid="canvas-drop-target"]'),
    ).toBeVisible({ timeout: 30_000 });
    await expect(page.locator('[data-testid="code-editor"]')).toBeHidden();
  });

  test("scene → Logic portals over the centre at 1280px", async ({ page }) => {
    await openToolsItem(page, "menu-item-logic-editor");

    await expect(
      page.locator('[data-testid="logic-graph-editor-host"]'),
    ).toBeAttached({ timeout: 30_000 });
    await expect(page.locator('[data-testid="recipe-picker"]')).toBeVisible({
      timeout: 30_000,
    });
  });
});
