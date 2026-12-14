/**
 * Playwright E2E tests for AI Panel v2 (PR4).
 *
 * Coverage:
 * - AI Assistant panel renders correctly when open
 * - Task mode selector buttons respond to clicks (Ask/Propose/Fix/Generate/Review)
 * - Prompt textarea accepts text input
 * - A real proposal (mock proxy) shows risk badge and affected surfaces
 *
 * TASK-104 rescue: every test opens the panel through the real
 * Tools > AI Assistant menu route (ensure-open poll pattern from
 * task96's openMenu). The previous spec called the `__openAIPanel`
 * test hook right after the topbar appeared, which hit the
 * controller's pending stub and never opened the panel; its fourth
 * test injected its own DOM and asserted against that. Both are
 * gone: the panel under test is always the real one.
 *
 * The proposal test points the panel at the mock AI proxy
 * (port 11436, started by playwright.full.config.ts) through the
 * `__aiProxyUrlOverride` seam that `fetchPropose` reads on every
 * request — the same seam ai-assisted-editing.spec.ts uses.
 */

import { expect, test, type Locator, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

const WASM_LOAD_TIMEOUT = 120_000;
const PANEL_TIMEOUT = 30_000;

/** Open a top-level menu by its trigger and return the dropdown. */
async function openMenu(page: Page, label: string): Promise<Locator> {
  const trigger = page.locator(
    `[data-testid="menu-${label.toLowerCase()}"] .menu-trigger`,
  );
  await expect(trigger).toBeVisible({ timeout: PANEL_TIMEOUT });
  const dropdown = page.locator('[data-testid="menu-dropdown"]');
  // Ensure-open: the trigger is a toggle and hovering it schedules
  // an open after 200ms (MenuDropdown); a blind click can land
  // after that timer and toggle the menu closed on slow runners.
  // Click only while no dropdown is visible.
  await expect
    .poll(
      async () => {
        if (await dropdown.isVisible()) return true;
        await trigger.click({ timeout: 5_000 }).catch(() => undefined);
        return dropdown.isVisible();
      },
      { timeout: PANEL_TIMEOUT },
    )
    .toBe(true);
  return dropdown;
}

/** Open the AI Assistant panel through the real Tools menu route. */
async function openAIPanel(page: Page): Promise<void> {
  const dropdown = await openMenu(page, "Tools");
  await dropdown.getByRole("menuitem", { name: "AI Assistant" }).click();
  await expect(page.locator(".ai-assistant-panel")).toBeVisible({
    timeout: PANEL_TIMEOUT,
  });
}

test.describe("AI Panel v2 (PR4 — AI Panel v2)", { tag: ["@full"] }, () => {
  test.beforeEach(async ({ page }) => {
    await page.goto("/?skip-welcome=1");
    await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
      timeout: WASM_LOAD_TIMEOUT,
    });
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    // TASK-104: open the panel through the real menu, never the hook.
    await openAIPanel(page);
  });

  /**
   * GIVEN the AI Assistant panel is open in scene mode
   * THEN it renders without errors
   */
  test("AI panel renders without errors when opened", async ({ page }) => {
    const aiPanel = page.locator(".ai-assistant-panel");
    await expect(aiPanel).toBeVisible({ timeout: PANEL_TIMEOUT });
    await expect(aiPanel.locator(".ai-panel-title")).toContainText(
      "AI Assistant",
    );
    // Empty state proves the panel body rendered, not just the shell.
    await expect(aiPanel.locator(".ai-empty-state")).toBeVisible();
  });

  /**
   * GIVEN the AI panel is open and the task mode selector is rendered
   * WHEN the user clicks each task mode button
   * THEN exactly that mode is pressed (aria-pressed follows the click)
   */
  test("task mode selector buttons respond to clicks", async ({ page }) => {
    const selector = page.locator('[data-testid="ai-task-mode-selector"]');
    await expect(selector).toBeVisible({ timeout: PANEL_TIMEOUT });

    // Default mode is "ask" (App.tsx useState<TaskMode>("ask")).
    await expect(
      page.locator('[data-testid="ai-task-mode-ask"]'),
    ).toHaveAttribute("aria-pressed", "true");

    const modes = ["propose", "fix", "generate", "review", "ask"] as const;
    for (const mode of modes) {
      const btn = page.locator(`[data-testid="ai-task-mode-${mode}"]`);
      await btn.click();
      await expect(btn).toHaveAttribute("aria-pressed", "true");
    }
  });

  /**
   * GIVEN the AI panel prompt textarea is visible
   * THEN it accepts text input and enables Submit
   */
  test("prompt textarea accepts text", async ({ page }) => {
    const textarea = page.locator(".ai-prompt-input");
    await expect(textarea).toBeVisible({ timeout: PANEL_TIMEOUT });
    await textarea.fill("Test prompt for AI assistant");
    await expect(textarea).toHaveValue("Test prompt for AI assistant");
    await expect(page.locator(".ai-submit-btn")).toBeEnabled();
  });

  /**
   * GIVEN the real AI panel open against the mock AI proxy
   * WHEN the user submits the prompt that maps to the sprite batch
   * THEN a real proposal card renders with its risk badge and the
   *      affected surfaces derived from its commands (the mock batch
   *      unwraps to CreateEntity + SetComponentField, which
   *      ProposalCard rates medium risk over scene + schema).
   *      No injected DOM: every locator below is rendered by the
   *      product from the proxy response.
   */
  test("real proposal shows risk badge and affected surfaces", async ({
    page,
  }) => {
    await page.evaluate(() => {
      (window as any).__aiProxyUrlOverride = "http://localhost:11436";
    });

    await page.locator(".ai-prompt-input").fill("create sprite");
    await page.locator(".ai-submit-btn").click();

    const card = page.locator(".proposal-card").first();
    await expect(card).toBeVisible({ timeout: PANEL_TIMEOUT });
    await expect(card.locator(".proposal-rationale")).toContainText(
      "Created a new sprite entity",
    );

    const impact = card.locator('[data-testid="proposal-impact-preview"]');
    await expect(impact).toBeVisible();
    await expect(
      card.locator('[data-testid="proposal-risk-medium"]'),
    ).toContainText("Medium risk");
    await expect(
      card.locator('[data-testid="proposal-surfaces"]'),
    ).toContainText("Affects:");
    await expect(
      card.locator('[data-testid="proposal-surfaces"]'),
    ).toContainText("scene");
  });
});
