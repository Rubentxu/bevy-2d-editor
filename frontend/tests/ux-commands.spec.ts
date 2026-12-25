import { test, expect, Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * Phase 3.2 — Command Palette (Ctrl+K) tests.
 *
 *  - Ctrl+K opens the command palette
 *  - Typing filters the visible commands
 *  - Enter executes the focused command
 *  - Escape closes the palette
 */



test.describe("UX Command Palette — Phase 3.2", { tag: ["@full"] }, () => {
  test.beforeEach(async ({ page }) => {
    await page.goto("/?skip-welcome=1");
    await page.goto("/?skip-welcome=1");
    await waitForEditorReady(page);
  });

  test("Ctrl+K opens the command palette", async ({ page }) => {
    // Ensure no input is focused
    await page.evaluate(() => {
      const active = document.activeElement as HTMLElement | null;
      if (active && typeof active.blur === "function") active.blur();
    });

    // Palette should not be visible initially
    await expect(page.locator('[data-testid="command-palette"]')).toHaveCount(0);

    // Open via Ctrl+K
    await page.keyboard.press("Control+k");

    await expect(page.locator('[data-testid="command-palette"]')).toBeVisible({
      timeout: 5_000,
    });
    await expect(page.locator('[data-testid="command-palette-input"]')).toBeFocused();

    // There must be at least 15 commands rendered (catalog has ~20; we cap
    // visible at 20).
    const items = page.locator('[data-testid^="command-palette-item-"]');
    const count = await items.count();
    expect(count).toBeGreaterThanOrEqual(15);
  });

  test("Typing filters the visible command list", async ({ page }) => {
    await page.evaluate(() => {
      const active = document.activeElement as HTMLElement | null;
      if (active && typeof active.blur === "function") active.blur();
    });
    await page.keyboard.press("Control+k");
    await expect(page.locator('[data-testid="command-palette"]')).toBeVisible();

    const input = page.locator('[data-testid="command-palette-input"]');
    await input.fill("undo");

    // "undo" should narrow the list — should match at least the Undo command
    await expect(
      page.locator('[data-testid="command-palette-item-edit.undo"]'),
    ).toHaveCount(1, { timeout: 2_000 });

    // And the result count should be smaller than the unfiltered list
    const filteredCount = await page
      .locator('[data-testid^="command-palette-item-"]')
      .count();
    expect(filteredCount).toBeLessThan(15);
  });

  test("Enter executes the focused command and closes the palette", async ({ page }) => {
    // Seed an empty scene so we can observe the Undo command's effect via
    // the entity counter (Undo on empty scene is a no-op, so use a
    // side-effect-free command: Add Entity).
    await page.evaluate(() =>
      (window as any).__editorTest__.load_scene_json(
        JSON.stringify({
          version: "1",
          scene_id: "ux-commands",
          name: "UX Commands",
          entities: [],
        }),
      ),
    );

    await page.evaluate(() => {
      const active = document.activeElement as HTMLElement | null;
      if (active && typeof active.blur === "function") active.blur();
    });
    await page.keyboard.press("Control+k");
    await expect(page.locator('[data-testid="command-palette"]')).toBeVisible();

    // Type "add entity" to isolate the Add Entity command (1 result).
    // TASK-446: the catalog label is "Add Entity" (Hierarchy term).
    await page.locator('[data-testid="command-palette-input"]').fill("add entity");
    await expect(
      page.locator('[data-testid="command-palette-item-edit.new-entity"]'),
    ).toHaveCount(1);

    const before = await page.evaluate(() => {
      const snap = (window as any).__editorTest__.get_scene_snapshot?.();
      const doc = typeof snap === "string" ? JSON.parse(snap) : snap;
      return doc?.entities?.length ?? 0;
    });

    // Press Enter — command runs and palette closes
    await page.keyboard.press("Enter");

    // Palette must be gone
    await expect(page.locator('[data-testid="command-palette"]')).toHaveCount(0, {
      timeout: 3_000,
    });

    // Entity count must have bumped
    await page.waitForFunction(
      (prev) => {
        const snap = (window as any).__editorTest__.get_scene_snapshot?.();
        const doc = typeof snap === "string" ? JSON.parse(snap) : snap;
        return (doc?.entities?.length ?? 0) > prev;
      },
      before,
      { timeout: 5_000 },
    );
  });

  test("Escape closes the command palette", async ({ page }) => {
    await page.evaluate(() => {
      const active = document.activeElement as HTMLElement | null;
      if (active && typeof active.blur === "function") active.blur();
    });
    await page.keyboard.press("Control+k");
    await expect(page.locator('[data-testid="command-palette"]')).toBeVisible();

    // Click the palette input to ensure focus, then press Escape from inside
    // the modal. This is more robust than `page.keyboard.press` when the
    // global focus has drifted (e.g. body / canvas).
    await page.locator('[data-testid="command-palette-input"]').focus();
    await page.keyboard.press("Escape");
    await expect(page.locator('[data-testid="command-palette"]')).not.toBeAttached({
      timeout: 5_000,
    });
  });
});