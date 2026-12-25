/**
 * Shared UI-operation helpers for the canonical-game journeys
 * (TASK-41 create-from-empty, TASK-46 shared UAT scenarios).
 *
 * Extracted verbatim from task41-canonical-game.spec.ts so both journeys
 * drive the editor through the same controls without duplicating helper
 * code. `page.evaluate` here only *reads* state (scene snapshot) for
 * assertions/locators; content is always created through real controls.
 *
 * Registry: docs/uat/scenarios.yaml (UAT-SHARED-001, UAT-SHARED-002).
 */

import { expect, type Page } from "@playwright/test";

export interface SnapEntity {
  id: string;
  name: string;
  components: Array<{ type_id: string }>;
}

export async function snapshot(
  page: Page,
): Promise<{ entities: SnapEntity[] }> {
  return page.evaluate(() => {
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    const raw = (window as any).__editorTest__.get_scene_snapshot?.();
    return typeof raw === "string" ? JSON.parse(raw) : raw;
  });
}

/**
 * TASK-360: the former OnboardingBanner strip is gone; the single
 * welcome surface is the WelcomeOverlay modal. Dismissing onboarding
 * now means skipping the welcome (which also persists the dismissal).
 * The exported name is kept so existing journeys keep compiling.
 */
export async function dismissOnboardingIfVisible(page: Page): Promise<void> {
  const btn = page.locator('[data-testid="welcome-skip-btn"]');
  if ((await btn.count()) > 0 && (await btn.isVisible().catch(() => false))) {
    await btn.click();
  }
}

/** Open a top-level menu and return its portaled dropdown. */
export async function openMenu(page: Page, label: string) {
  await page.locator(`[data-testid="menu-${label}"] .menu-trigger`).click();
  return page.locator('[data-testid="menu-dropdown"]');
}

/** File > Save Scene... -> fill the modal name -> confirm -> success toast. */
export async function saveSceneViaUi(page: Page, name: string): Promise<void> {
  const dropdown = await openMenu(page, "file");
  await dropdown.locator('[data-testid="save-btn"]').click();
  const input = page.locator('[data-testid="save-scene-name-input"]');
  await expect(input).toBeVisible({ timeout: 10_000 });
  await input.fill(name);
  await page.locator('[data-testid="save-scene-confirm-btn"]').click();
  await expect(page.locator('[data-testid="save-scene-modal"]')).toHaveCount(0);
  // Visible save confirmation (TASK-41 fix 4). Toasts auto-dismiss in 5s,
  // so assert immediately after confirming.
  await expect(page.locator('[data-testid="toast-success"]')).toBeVisible({
    timeout: 10_000,
  });
  await expect(page.locator('[data-testid="toast-success"]')).toContainText(
    `Saved scene "${name}"`,
  );
}

/** File > Load Project — the real reopen control after a page reload. */
export async function loadProjectViaUi(page: Page): Promise<void> {
  const dropdown = await openMenu(page, "file");
  await dropdown.locator('[data-testid="load-btn"]').click();
}
