/**
 * TASK-458 (E-006) — The dirty-delete guard must appear with a
 * single open scene.
 *
 * Characterization at HEAD (pre-fix): SceneTabs has no close "×"
 * and no menu/shortcut delete; the only delete path is the tab
 * context menu, where TASK-444 renders Delete DISABLED whenever
 * one scene remains (backend LAST_SCENE) — dirty or not. So with
 * a single dirty scene the guard (UnsavedChangesDialog) was
 * unreachable from that action, and the only discard routes were
 * switching to a second scene (guarded) or the browser
 * beforeunload prompt on page close/reload.
 *
 * Contract after the fix (TASK-444 policy preserved — zero scenes
 * stays unreachable): with exactly one DIRTY scene, Delete is
 * enabled and opens the same UnsavedChangesDialog as the
 * tab-switch guard. Cancel keeps scene + changes; Discard
 * reverts the scene to its saved baseline in place (the scene
 * stays open, clean); Save persists it. With one CLEAN scene,
 * Delete stays disabled with its reason.
 */
import { expect, Page, test } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import {
  dismissOnboardingIfVisible,
  saveSceneViaUi,
} from "./helpers/canonical-ui";

const WASM_LOAD_TIMEOUT = 120_000;

async function activeTabTestId(page: Page): Promise<string> {
  const id = await page.evaluate(() =>
    document
      .querySelector('[data-testid="scene-tabs"] .scene-tab.active')
      ?.getAttribute("data-testid"),
  );
  expect(id, "active scene tab testid").toBeTruthy();
  return id!;
}

async function tabCount(page: Page): Promise<number> {
  return page
    .locator('[data-testid="scene-tabs"] .scene-tab:not(.scene-tab-new-btn)')
    .count();
}

async function expectDot(page: Page, testId: string, dirty: boolean): Promise<void> {
  await expect
    .poll(async () => page.locator(`[data-testid="${testId}-dot"]`).count(), {
      timeout: 15_000,
    })
    .toBe(dirty ? 1 : 0);
}

async function hierarchyText(page: Page): Promise<string> {
  return page.evaluate(() =>
    Array.from(document.querySelectorAll('[data-testid^="hierarchy-entity-"]'))
      .map((e) => e.textContent ?? "")
      .join(" | "),
  );
}

async function dismissToasts(page: Page): Promise<void> {
  const dismiss = page.locator('[data-testid="toast-dismiss"]');
  for (let i = 0; i < 10 && (await dismiss.count()) > 0; i++) {
    try {
      await dismiss.first().click();
    } catch {
      break;
    }
  }
}

/** Right-click the sole tab and return its Delete button. */
async function openSoleTabMenu(page: Page, testId: string) {
  await page.locator(`[data-testid="${testId}"]`).click({ button: "right" });
  const btn = page.locator('[data-testid="scene-tab-delete-btn"]');
  await expect(btn).toBeVisible({ timeout: 10_000 });
  return btn;
}

test.describe("TASK-458 single-scene dirty guard (E-006)", () => {
  test("sole dirty scene: Delete opens the unsaved guard; Cancel keeps, Discard reverts in place, Save persists", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    page.setDefaultTimeout(30_000);
    await page.setViewportSize({ width: 1920, height: 1080 });
    await page.goto("/?skip-welcome=1");
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    await page.waitForTimeout(1000);
    await dismissOnboardingIfVisible(page);

    // ── Fresh editor: exactly one scene (TASK-454 tab) ──
    await expect
      .poll(async () => tabCount(page), { timeout: 30_000 })
      .toBe(1);
    const crumb = page.locator('[data-testid="mode-context-bar-target"]');
    const sceneName = ((await crumb.textContent()) ?? "").trim();
    expect(sceneName.length).toBeGreaterThan(0);
    let tabId = await activeTabTestId(page);

    // ── Establish a saved baseline, then make the sole scene dirty ──
    // Saving registers the scene under its name, so the tab's
    // testid changes — re-read it after the save.
    await saveSceneViaUi(page, sceneName);
    await dismissToasts(page);
    tabId = await activeTabTestId(page);
    await expectDot(page, tabId, false);

    // Clean single scene: TASK-444 policy intact — Delete disabled.
    const cleanDelete = await openSoleTabMenu(page, tabId);
    await expect(cleanDelete).toBeDisabled();
    expect(((await cleanDelete.getAttribute("title")) ?? "").toLowerCase()).toContain(
      "last",
    );
    await page.keyboard.press("Escape");

    await page.locator('[data-testid="add-entity-btn"]').first().click();
    await page.waitForTimeout(1200);
    await expectDot(page, tabId, true);
    await expect(page.locator(`[data-testid="${tabId}"]`)).toHaveAttribute(
      "aria-label",
      /unsaved/i,
    );
    const entityWhileDirty = await hierarchyText(page);
    expect(entityWhileDirty.length).toBeGreaterThan(0);

    // ── Delete on the sole DIRTY scene opens the existing guard ──
    const dirtyDelete = await openSoleTabMenu(page, tabId);
    await expect(dirtyDelete).toBeEnabled();
    await dirtyDelete.click();
    // The wrapper has no box of its own; the dialog inside is the
    // visible surface (same shape as TASK-444's dirty-delete guard).
    await expect(
      page.locator('[data-testid="scene-last-delete-dirty-confirm"]'),
    ).toHaveCount(1, { timeout: 10_000 });
    await expect(page.locator('[data-testid="unsaved-dialog"]')).toBeVisible({
      timeout: 10_000,
    });

    // Cancel: scene + changes conserved, still one tab.
    await page.locator('[data-testid="unsaved-cancel-btn"]').click();
    await expect(page.locator('[data-testid="unsaved-dialog"]')).toHaveCount(0, {
      timeout: 10_000,
    });
    await expect
      .poll(() => hierarchyText(page), { timeout: 15_000 })
      .toBe(entityWhileDirty);
    await expectDot(page, tabId, true);
    expect(await tabCount(page)).toBe(1);

    // ── Discard: revert to the saved baseline in place ──
    const dirtyDelete2 = await openSoleTabMenu(page, tabId);
    await dirtyDelete2.click();
    await expect(page.locator('[data-testid="unsaved-dialog"]')).toBeVisible({
      timeout: 10_000,
    });
    await page.locator('[data-testid="unsaved-discard-btn"]').click();
    await expect(page.locator('[data-testid="unsaved-dialog"]')).toHaveCount(0, {
      timeout: 15_000,
    });
    await expect.poll(() => hierarchyText(page), { timeout: 15_000 }).not.toBe(
      entityWhileDirty,
    );
    await expectDot(page, tabId, false);
    // Zero scenes unreachable: the same sole scene is still open.
    expect(await tabCount(page)).toBe(1);
    await expect(page.locator(`[data-testid="${tabId}"]`)).toBeVisible();

    // ── Save resolution: edit again, guard → Save keeps the edit ──
    await page.locator('[data-testid="add-entity-btn"]').first().click();
    await page.waitForTimeout(1200);
    await expectDot(page, tabId, true);
    const entityBeforeSave = await hierarchyText(page);
    expect(entityBeforeSave.length).toBeGreaterThan(0);

    const dirtyDelete3 = await openSoleTabMenu(page, tabId);
    await dirtyDelete3.click();
    await expect(page.locator('[data-testid="unsaved-dialog"]')).toBeVisible({
      timeout: 10_000,
    });
    await page.locator('[data-testid="unsaved-save-btn"]').click();
    await expect(page.locator('[data-testid="unsaved-dialog"]')).toHaveCount(0, {
      timeout: 15_000,
    });
    await dismissToasts(page);
    await expect
      .poll(() => hierarchyText(page), { timeout: 15_000 })
      .toBe(entityBeforeSave);
    await expectDot(page, tabId, false);
    expect(await tabCount(page)).toBe(1);

    // Registry still holds exactly the sole scene (no zero-scene state).
    const registry = await page.evaluate(async () => {
      const w = window as any;
      return (w.__editorTest__.list_scenes_extended() as any[]).map(
        (s) => s.id,
      );
    });
    expect(registry.length).toBe(1);
  });
});
