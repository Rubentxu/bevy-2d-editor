import { test, expect, Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * TASK-360 — Single welcome surface.
 *
 * Validates the coherent contract that replaced the former pair of
 * overlapping welcomes (WelcomeOverlay modal + OnboardingBanner strip):
 *  1. On first visit exactly ONE welcome surface exists — the
 *     WelcomeOverlay modal; the onboarding banner never renders.
 *  2. Skip (and the × close button) persist the dismissal: after a
 *     reload neither surface reappears.
 *
 * The Welcome overlay is gated by OPFS `welcome-dismissed.json`,
 * mirrored to localStorage `bevy-2d-editor:welcome-dismissed`.
 */

async function clearBothDismissedFlags(page: Page): Promise<void> {
  // Clear the persisted dismissal so we simulate a true first-visit state
  await page.evaluate(async () => {
    try {
      localStorage.removeItem("bevy-2d-editor:welcome-dismissed");
      // Legacy banner keys (pre-TASK-360) — harmless if absent.
      localStorage.removeItem("bevy-2d-editor:onboarding-dismissed");
    } catch {
      /* storage unavailable */
    }
    try {
      const opfs = (navigator as any).storage?.getDirectory;
      if (typeof opfs !== "function") return;
      const root = await (navigator as any).storage.getDirectory();
      const dir = await root.getDirectoryHandle("bevy-2d-editor", {
        create: false,
      });
      // welcome-dismissed.json
      try {
        await dir.removeEntry("welcome-dismissed.json");
      } catch { /* missing */ }
      // .bevy/onboarding.json (legacy banner flag)
      let bevydir: FileSystemDirectoryHandle;
      try {
        bevydir = await dir.getDirectoryHandle(".bevy", { create: false });
      } catch {
        return; // .bevy dir doesn't exist yet
      }
      try {
        await bevydir.removeEntry("onboarding.json");
      } catch { /* missing */ }
    } catch {
      /* OPFS unsupported */
    }
  });
}

test.describe("Single welcome surface (TASK-360)", { tag: ["@full"] }, () => {
  test.beforeEach(async ({ page }) => {
    await page.goto("/");
    await page.goto("/?skip-welcome=1");
    await waitForEditorReady(page);
    await clearBothDismissedFlags(page);
    // Navigate to "/" without ?skip-welcome=1 so the Welcome overlay is
    // not suppressed and the cleared state reads as a true first visit.
    // (page.reload() would preserve the skip-welcome query string.)
    await page.goto("/");
    await waitForEditorReady(page);
  });

  test("first visit shows exactly one welcome — the overlay, never the banner", async ({ page }) => {
    const welcomeOverlay = page.locator('[data-testid="welcome-overlay"]');
    const onboardingBanner = page.locator('[data-testid="onboarding-banner"]');

    await expect(welcomeOverlay).toBeVisible();
    await expect(onboardingBanner).toHaveCount(0);
  });

  test("Skip persists across reload — welcome does not reappear and no banner follows", async ({ page }) => {
    const welcomeOverlay = page.locator('[data-testid="welcome-overlay"]');
    const onboardingBanner = page.locator('[data-testid="onboarding-banner"]');
    const skipBtn = page.locator('[data-testid="welcome-skip-btn"]');

    await expect(welcomeOverlay).toBeVisible();
    // The control tells the truth: skipping means don't show again.
    await expect(skipBtn).toContainText("don't show again");

    await skipBtn.click();
    await expect(welcomeOverlay).not.toBeVisible();
    await expect(onboardingBanner).toHaveCount(0);

    // Reload — the welcome stays gone for good.
    await page.reload();
    await waitForEditorReady(page);
    await page.waitForTimeout(500);

    await expect(welcomeOverlay).toHaveCount(0);
    await expect(onboardingBanner).toHaveCount(0);
  });

  test("the × close button also dismisses for good", async ({ page }) => {
    const welcomeOverlay = page.locator('[data-testid="welcome-overlay"]');
    const closeBtn = page.locator('[data-testid="welcome-close-btn"]');

    await expect(welcomeOverlay).toBeVisible();
    await closeBtn.click();
    await expect(welcomeOverlay).not.toBeVisible();

    await page.reload();
    await waitForEditorReady(page);
    await page.waitForTimeout(500);

    await expect(welcomeOverlay).toHaveCount(0);
    await expect(page.locator('[data-testid="onboarding-banner"]')).toHaveCount(0);
  });
});
