/**
 * TASK-488 (R10-H) — Provisional (pre-first-save) open scene vs
 * registered scene identity.
 *
 * Characterization at HEAD (pre-fix, code-read): useScenes
 * synthesizes a tab for the open document with the same SceneInfo
 * shape as registry entries, and handleSaveShortcut found that
 * synthetic entry by id — so Ctrl+S on the initial unpersisted
 * document direct-saved under its working title, skipping the
 * first-save naming dialog entirely (no Cancel). Rename/delete/
 * save-and-switch/discard-in-place likewise handed the synthetic
 * id/name to backend registry operations as if it were a persisted
 * destination, and overlapping refresh() calls (event + focus +
 * poll) could publish out of order.
 *
 * Defined behavior (this spec):
 *  1. Ctrl+S on a provisional scene opens the naming modal (same
 *     as Save As); Cancel preserves document, tab and dirty state.
 *     Confirming reconciles to exactly ONE registered tab, dirty
 *     cleared, registry holding exactly that scene. A burst of
 *     overlapping scene-changed/focus refresh triggers after the
 *     save never duplicates, drops or re-dirties the tab.
 *  2. Ctrl+S on a REGISTERED scene direct-saves (no modal).
 *  3. Provisional rename is not offered (menu disabled, no inline
 *     editor); guard Discard refuses explicitly (no saved baseline)
 *     preserving edits; guard Save routes to the naming modal —
 *     cancel preserves, confirm registers the sole scene.
 */
import { expect, Page, test } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { dismissOnboardingIfVisible } from "./helpers/canonical-ui";

const WASM_LOAD_TIMEOUT = 120_000;
const SAVED_NAME = "Task488A";

async function tabCount(page: Page): Promise<number> {
  return page
    .locator('[data-testid="scene-tabs"] .scene-tab:not(.scene-tab-new-btn)')
    .count();
}

async function activeTab(page: Page): Promise<{ testId: string; name: string }> {
  const info = await page.evaluate(() => {
    const el = document.querySelector(
      '[data-testid="scene-tabs"] .scene-tab.active',
    );
    return {
      testId: el?.getAttribute("data-testid") ?? "",
      name: el?.querySelector(".scene-tab-name")?.textContent?.trim() ?? "",
    };
  });
  expect(info.testId, "active scene tab testid").toBeTruthy();
  expect(info.name.length, "active scene tab name").toBeGreaterThan(0);
  return info;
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

async function registryIds(page: Page): Promise<string[]> {
  return page.evaluate(async () => {
    const w = window as any;
    return (w.__editorTest__.list_scenes_extended() as any[]).map((s) => s.id);
  });
}

async function addEntity(page: Page): Promise<void> {
  await page.locator('[data-testid="add-entity-btn"]').first().click();
  await page.waitForTimeout(1200);
}

async function openFreshEditor(page: Page): Promise<string> {
  await page.setViewportSize({ width: 1920, height: 1080 });
  await page.goto("/?skip-welcome=1");
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.waitForTimeout(1000);
  await dismissOnboardingIfVisible(page);
  await expect.poll(async () => tabCount(page), { timeout: 30_000 }).toBe(1);
  const crumb = page.locator('[data-testid="mode-context-bar-target"]');
  return ((await crumb.textContent()) ?? "").trim();
}

async function openSoleTabDelete(page: Page, testId: string) {
  await page.locator(`[data-testid="${testId}"]`).click({ button: "right" });
  const btn = page.locator('[data-testid="scene-tab-delete-btn"]');
  await expect(btn).toBeVisible({ timeout: 10_000 });
  return btn;
}

test.describe("TASK-488 provisional vs registered scene identity (R10-H)", () => {
  test("Ctrl+S on provisional opens naming modal (cancel preserves, confirm reconciles to one registered tab); registered Ctrl+S direct-saves", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    page.setDefaultTimeout(30_000);
    const provisionalName = await openFreshEditor(page);
    expect(provisionalName.length).toBeGreaterThan(0);
    const provisional = await activeTab(page);
    expect(provisional.name).toBe(provisionalName);
    expect(await registryIds(page)).toEqual([]);

    // Edit → provisional tab goes dirty, still unregistered.
    await addEntity(page);
    await expectDot(page, provisional.testId, true);
    const hierarchyWhileDirty = await hierarchyText(page);
    expect(hierarchyWhileDirty.length).toBeGreaterThan(0);

    // Ctrl+S on provisional: naming modal, NOT a direct save.
    await page.keyboard.press("Control+s");
    await expect(page.locator('[data-testid="save-scene-modal"]')).toBeVisible({
      timeout: 15_000,
    });
    expect(await registryIds(page)).toEqual([]);

    // Cancel: document, tab and dirty state all preserved.
    await page.locator('[data-testid="save-scene-cancel-btn"]').click();
    await expect(page.locator('[data-testid="save-scene-modal"]')).toHaveCount(0);
    expect(await tabCount(page)).toBe(1);
    await expectDot(page, provisional.testId, true);
    await expect.poll(() => hierarchyText(page)).toBe(hierarchyWhileDirty);
    expect(await registryIds(page)).toEqual([]);

    // Save As (Ctrl+Shift+S): same naming modal → confirm registers.
    await page.keyboard.press("Control+Shift+s");
    await expect(page.locator('[data-testid="save-scene-modal"]')).toBeVisible({
      timeout: 15_000,
    });
    await page.locator('[data-testid="save-scene-name-input"]').fill(SAVED_NAME);
    await page.locator('[data-testid="save-scene-confirm-btn"]').click();
    await expect(page.locator('[data-testid="toast-success"]')).toContainText(
      `Saved scene "${SAVED_NAME}"`,
      { timeout: 15_000 },
    );
    await expect.poll(() => registryIds(page), { timeout: 20_000 }).toEqual([
      SAVED_NAME,
    ]);

    // Reconciled: exactly one tab, registered id, clean, selected.
    await expect.poll(async () => tabCount(page), { timeout: 15_000 }).toBe(1);
    const registeredTestId = `scene-tab-${SAVED_NAME}`;
    await expect(page.locator(`[data-testid="${registeredTestId}"]`)).toHaveAttribute(
      "aria-selected",
      "true",
    );
    await expect(page.locator(`[data-testid="${registeredTestId}"]`)).toHaveAttribute(
      "aria-label",
      SAVED_NAME,
    );
    await expectDot(page, registeredTestId, false);
    await expect.poll(() => hierarchyText(page)).toBe(hierarchyWhileDirty);

    // Out-of-order burst: overlapping refresh triggers after the
    // save must not duplicate/drop/re-dirty the reconciled tab.
    await page.evaluate(() => {
      for (let i = 0; i < 30; i++) {
        window.dispatchEvent(new Event("focus"));
        window.dispatchEvent(new Event("bevy-scene-changed"));
      }
    });
    await page.waitForTimeout(3000);
    expect(await tabCount(page)).toBe(1);
    await expectDot(page, registeredTestId, false);
    expect(await registryIds(page)).toEqual([SAVED_NAME]);

    // Registered Ctrl+S: direct save, no modal, dirty cleared.
    await addEntity(page);
    await expectDot(page, registeredTestId, true);
    await page.keyboard.press("Control+s");
    await expect(page.locator('[data-testid="toast-success"]')).toContainText(
      `Saved scene "${SAVED_NAME}"`,
      { timeout: 15_000 },
    );
    expect(await page.locator('[data-testid="save-scene-modal"]').count()).toBe(0);
    await expectDot(page, registeredTestId, false);
    expect(await tabCount(page)).toBe(1);
    expect(await registryIds(page)).toEqual([SAVED_NAME]);
  });

  test("provisional rename refused in UI; guard Discard explicit refusal preserves edits; guard Save routes to naming modal", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    page.setDefaultTimeout(30_000);
    const provisionalName = await openFreshEditor(page);
    const provisional = await activeTab(page);
    expect(await registryIds(page)).toEqual([]);

    await addEntity(page);
    await expectDot(page, provisional.testId, true);
    const hierarchyWhileDirty = await hierarchyText(page);
    expect(hierarchyWhileDirty.length).toBeGreaterThan(0);

    // Rename: double-click must not open the inline editor…
    await page.locator(`[data-testid="${provisional.testId}"]`).dblclick();
    await expect(page.locator(".scene-tab-rename-input")).toHaveCount(0);
    // …and the context-menu Rename is disabled with its reason.
    await page.locator(`[data-testid="${provisional.testId}"]`).click({ button: "right" });
    const renameBtn = page.locator(".scene-tab-context-menu button", {
      hasText: "Rename",
    });
    await expect(renameBtn).toBeVisible({ timeout: 10_000 });
    await expect(renameBtn).toBeDisabled();
    expect((await renameBtn.getAttribute("title")) ?? "").toContain(
      "Save the scene first",
    );
    await page.keyboard.press("Escape");

    // Guard Discard on provisional: explicit refusal, edits kept.
    const del1 = await openSoleTabDelete(page, provisional.testId);
    await expect(del1).toBeEnabled();
    await del1.click();
    await expect(page.locator('[data-testid="unsaved-dialog"]')).toBeVisible({
      timeout: 10_000,
    });
    await page.locator('[data-testid="unsaved-discard-btn"]').click();
    await expect(page.locator('[data-testid="toast-error"]')).toContainText(
      "has no saved version to discard to",
      { timeout: 10_000 },
    );
    expect(await tabCount(page)).toBe(1);
    await expectDot(page, provisional.testId, true);
    await expect.poll(() => hierarchyText(page)).toBe(hierarchyWhileDirty);
    expect(await registryIds(page)).toEqual([]);

    // Guard Save on provisional: naming modal (not raw in-place
    // save under the working title). Cancel there preserves all.
    const del2 = await openSoleTabDelete(page, provisional.testId);
    await del2.click();
    await expect(page.locator('[data-testid="unsaved-dialog"]')).toBeVisible({
      timeout: 10_000,
    });
    await page.locator('[data-testid="unsaved-save-btn"]').click();
    await expect(page.locator('[data-testid="save-scene-modal"]')).toBeVisible({
      timeout: 15_000,
    });
    await page.locator('[data-testid="save-scene-cancel-btn"]').click();
    await expect(page.locator('[data-testid="save-scene-modal"]')).toHaveCount(0);
    expect(await tabCount(page)).toBe(1);
    await expectDot(page, provisional.testId, true);
    await expect.poll(() => hierarchyText(page)).toBe(hierarchyWhileDirty);
    expect(await registryIds(page)).toEqual([]);

    // Guard Save → modal confirm: sole scene becomes registered.
    const del3 = await openSoleTabDelete(page, provisional.testId);
    await del3.click();
    await expect(page.locator('[data-testid="unsaved-dialog"]')).toBeVisible({
      timeout: 10_000,
    });
    await page.locator('[data-testid="unsaved-save-btn"]').click();
    await expect(page.locator('[data-testid="save-scene-modal"]')).toBeVisible({
      timeout: 15_000,
    });
    await page.locator('[data-testid="save-scene-confirm-btn"]').click();
    await expect(page.locator('[data-testid="toast-success"]')).toContainText(
      `Saved scene "${provisionalName}"`,
      { timeout: 15_000 },
    );
    await expect.poll(() => registryIds(page), { timeout: 20_000 }).toEqual([
      provisionalName,
    ]);
    expect(await tabCount(page)).toBe(1);
    const registered = await activeTab(page);
    await expectDot(page, registered.testId, false);
    await expect.poll(() => hierarchyText(page)).toBe(hierarchyWhileDirty);
  });
});
