import { test, expect, type Locator, type Page } from "@playwright/test";
import { readFileSync } from "fs";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * TASK-448 — About shows the real package version.
 *
 * Characterization before the fix: the About dialog hardcoded
 * "Bevy 2D Editor v0.80.0" in AppShell.tsx while frontend/package.json
 * declared 0.110.13, so the visible text was stale on every release.
 *
 * After the fix AppShell imports `version` from ../../package.json
 * (the single source) and renders `Bevy 2D Editor v${version}`. This
 * spec reads that same package.json at runtime, opens Help > About
 * through the real menu, and asserts the dialog's visible message is
 * exactly the expected string — so a future version bump moves the
 * expectation with the source instead of pinning a literal here.
 */
const pkg = JSON.parse(
  readFileSync(new URL("../package.json", import.meta.url), "utf8"),
) as { version: string };
const EXPECTED = `Bevy 2D Editor v${pkg.version}`;

async function focusMenuItem(item: Locator): Promise<void> {
  await expect
    .poll(
      async () => {
        await item.focus();
        return item.evaluate((el) => document.activeElement === el);
      },
      { timeout: 15_000 },
    )
    .toBe(true);
}

async function boot(page: Page) {
  await page.goto("/?skip-welcome=1");
  await waitForEditorReady(page);
}

test("TASK-448: About dialog shows the version from package.json", async ({
  page,
}) => {
  await boot(page);

  const helpTrigger = page.locator('[data-testid="menu-help"] .menu-trigger');
  await helpTrigger.focus();
  await expect(helpTrigger).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(page.locator('[data-testid="menu-dropdown"]')).toBeVisible({
    timeout: 10_000,
  });
  const aboutItem = page
    .locator('[data-testid="menu-dropdown"] button:has-text("About")')
    .first();
  await focusMenuItem(aboutItem);
  await page.keyboard.press("Enter");

  const dialog = page.locator('[data-testid="confirm-dialog"]');
  await expect(dialog).toBeVisible({ timeout: 10_000 });
  await expect(dialog.locator("p")).toHaveText(EXPECTED);
});
