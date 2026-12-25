import { test, expect } from "@playwright/test";

const WASM_LOAD_TIMEOUT = 120_000;

test.describe("Keyboard Shortcuts — Undo/Redo", { tag: ["@full"] }, () => {
  test("Ctrl+Z undo removes an entity from hierarchy (pixel diff > 0 confirmed)", async ({ page }) => {
    await page.goto("/?skip-welcome=1");
    await expect(page.locator('[data-testid="topbar"]')).toBeVisible({ timeout: WASM_LOAD_TIMEOUT });

    await page.waitForFunction(
      () =>
        typeof (window as any).__editorTest__.load_scene_json === "function" &&
        typeof (window as any).__editorTest__.dispatch_command === "function",
      { timeout: WASM_LOAD_TIMEOUT }
    );

    await page.evaluate(() =>
      (window as any).__editorTest__.load_scene_json(
        JSON.stringify({
          version: "0.1",
          scene_id: "shortcuts-test",
          name: "Shortcuts Test",
          entities: [],
        })
      )
    );

    await page.evaluate(() =>
      (window as any).__editorTest__.dispatch_command(
        JSON.stringify({
          command: {
            type: "CreateEntity",
            id: "e1",
            name: "Entity One",
            components: [{ type_id: "editor.Name", values: { name: "Entity One" } }],
          },
          metadata: { authorship: "test", timestamp: 0 },
        })
      )
    );

    await expect(page.locator('[data-testid="hierarchy-entity-e1"]')).toBeVisible({ timeout: 10_000 });

    // Focus the hierarchy row via a real click so Ctrl+Z reaches the editor
    // shortcut handler instead of an input-focus guard or a pending effect.
    await page.locator('[data-testid="hierarchy-entity-e1"]').click();
    await expect(page.locator('[data-testid="hierarchy-entity-e1"]')).toBeFocused();
    await page.waitForTimeout(300);

    const hierarchyPanel = page.locator('[data-testid="hierarchy-panel"]');

    const beforeScreenshot = await hierarchyPanel.screenshot();

    // Undo
    await page.keyboard.press("Control+z");
    await page.waitForTimeout(500);
    await expect(page.locator('[data-testid="hierarchy-entity-e1"]')).not.toBeVisible();

    const afterScreenshot = await hierarchyPanel.screenshot();

    // Pixel diff: entity present vs gone must produce different captures.
    expect(beforeScreenshot).not.toEqual(afterScreenshot);

    // Verify entity count changed (DOM-level proof)
    const afterCount = await page.evaluate(() => {
      const snapshot = (window as any).__editorTest__.get_scene_snapshot?.();
      if (!snapshot) return -1;
      const doc = typeof snapshot === "string" ? JSON.parse(snapshot) : snapshot;
      return doc?.entities?.length ?? -1;
    });

    // Entity should be gone (scene had 1 entity, undo removes it)
    expect(afterCount).toBe(0);
  });

  test("Ctrl+Z undo then Ctrl+Y redo restores entity (pixel diff ≤ 0.1%)", async ({ page }) => {
    await page.goto("/?skip-welcome=1");
    await expect(page.locator('[data-testid="topbar"]')).toBeVisible({ timeout: WASM_LOAD_TIMEOUT });

    await page.waitForFunction(
      () =>
        typeof (window as any).__editorTest__.load_scene_json === "function" &&
        typeof (window as any).__editorTest__.dispatch_command === "function" &&
        typeof (window as any).__editorTest__.undo === "function" &&
        typeof (window as any).__editorTest__.redo === "function",
      { timeout: WASM_LOAD_TIMEOUT }
    );

    await page.evaluate(() =>
      (window as any).__editorTest__.load_scene_json(
        JSON.stringify({
          version: "0.1",
          scene_id: "undo-redo-test",
          name: "Undo Redo Test",
          entities: [],
        })
      )
    );

    await page.evaluate(() =>
      (window as any).__editorTest__.dispatch_command(
        JSON.stringify({
          command: {
            type: "CreateEntity",
            id: "redo-e1",
            name: "RedoTest",
            components: [{ type_id: "editor.Name", values: { name: "RedoTest" } }],
          },
          metadata: { authorship: "test", timestamp: 0 },
        })
      )
    );

    await expect(page.locator('[data-testid="hierarchy-entity-redo-e1"]')).toBeVisible({ timeout: 10_000 });

    // Focus the hierarchy row via a real click so Ctrl+Z/Ctrl+Y reach the
    // editor shortcut handler instead of an input-focus guard.
    await page.locator('[data-testid="hierarchy-entity-redo-e1"]').click();
    await expect(page.locator('[data-testid="hierarchy-entity-redo-e1"]')).toBeFocused();
    await page.waitForTimeout(300);

    const hierarchyPanel = page.locator('[data-testid="hierarchy-panel"]');

    await page.keyboard.press("Control+z");
    await page.waitForTimeout(500);
    await expect(page.locator('[data-testid="hierarchy-entity-redo-e1"]')).not.toBeVisible();

    await page.keyboard.press("Control+y");
    await page.waitForTimeout(500);
    await expect(page.locator('[data-testid="hierarchy-entity-redo-e1"]')).toBeVisible();

    // The roundtrip verification: the final state must be visually identical to the
    // stored baseline (single platform-suffixed file in tests/baselines/).
    await expect(hierarchyPanel).toHaveScreenshot("undo-redo-roundtrip-baseline.png", {
      // Baseline generated on a dev machine; CI runner AA differs by 74px
      // (run 49430185743). 200px covers that variance and stays far below a
      // one-row UI change (~7,800px), so a real roundtrip diff still fails.
      maxDiffPixels: 200,
    });
  });

  test("Ctrl+Z does not trigger editor undo when focus is in input", async ({ page }) => {
    await page.goto("/?skip-welcome=1");
    await expect(page.locator('[data-testid="topbar"]')).toBeVisible({ timeout: WASM_LOAD_TIMEOUT });

    await page.waitForFunction(
      () =>
        typeof (window as any).__editorTest__.load_scene_json === "function" &&
        typeof (window as any).__editorTest__.dispatch_command === "function" &&
        typeof (window as any).__editorTest__.get_log_state === "function",
      { timeout: WASM_LOAD_TIMEOUT }
    );

    await page.evaluate(() =>
      (window as any).__editorTest__.load_scene_json(
        JSON.stringify({
          version: "0.1",
          scene_id: "input-guard-test",
          name: "Input Guard Test",
          entities: [],
        })
      )
    );

    await page.evaluate(() =>
      (window as any).__editorTest__.dispatch_command(
        JSON.stringify({
          command: {
            type: "CreateEntity",
            id: "input-guard-e1",
            name: "GuardTest",
            components: [{ type_id: "editor.Name", values: { name: "GuardTest" } }],
          },
          metadata: { authorship: "test", timestamp: 0 },
        })
      )
    );

    await expect(page.locator('[data-testid="hierarchy-entity-input-guard-e1"]')).toBeVisible({ timeout: 10_000 });
    await page.locator('[data-testid="hierarchy-entity-input-guard-e1"]').click();
    await page.waitForTimeout(300);

    const stateBefore = JSON.parse(
      await page.evaluate(() => (window as any).__editorTest__.get_log_state())
    );
    expect(stateBefore.can_undo).toBe(true);

    const nameInput = page.locator('input.entity-name');
    await nameInput.focus();
    await expect(nameInput).toBeFocused();
    await page.waitForTimeout(200);

    await page.keyboard.press("Control+z");
    await page.waitForTimeout(500);

    // Entity should still be visible (editor undo was blocked by input guard)
    await expect(page.locator('[data-testid="hierarchy-entity-input-guard-e1"]')).toBeVisible();
  });

  test("Ctrl+Z with no entries does nothing (can_undo=false)", async ({ page }) => {
    await page.goto("/?skip-welcome=1");
    await expect(page.locator('[data-testid="topbar"]')).toBeVisible({ timeout: WASM_LOAD_TIMEOUT });

    await page.waitForFunction(
      () =>
        typeof (window as any).__editorTest__.load_scene_json === "function" &&
        typeof (window as any).__editorTest__.get_log_state === "function",
      { timeout: WASM_LOAD_TIMEOUT }
    );

    await page.evaluate(() =>
      (window as any).__editorTest__.load_scene_json(
        JSON.stringify({
          version: "0.1",
          scene_id: "noop-test",
          name: "Noop Test",
          entities: [],
        })
      )
    );

    const state = JSON.parse(
      await page.evaluate(() => (window as any).__editorTest__.get_log_state())
    );
    expect(state.can_undo).toBe(false);

    await page.keyboard.press("Control+z");
    await page.waitForTimeout(500);

    const stateAfter = JSON.parse(
      await page.evaluate(() => (window as any).__editorTest__.get_log_state())
    );
    expect(stateAfter.can_undo).toBe(false);
    expect(stateAfter.size).toBe(0);
  });
});
