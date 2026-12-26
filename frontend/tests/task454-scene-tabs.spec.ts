/**
 * TASK-454 (E-011) — Scene tabs must render for the OPEN scenes.
 *
 * Characterization at HEAD (probes 2026-12-26): SceneTabs always
 * mounts inside CenterDock (never in the header, never gated by
 * editorMode), but the list it renders came only from the backend
 * registry. A freshly opened editor's active working scene
 * ("Untitled", pre-first-save) has NO registry entry, so the tab
 * row rendered empty and only the breadcrumb named the active
 * scene — the exact E-011 symptom. The fix anchors the list in
 * useScenes to the open document: the active scene always gets a
 * tab (matched by name in the registry, or synthesized from the
 * snapshot identity).
 *
 * This spec walks the full journey:
 *  1. Fresh editor: exactly one tab, for the active scene named
 *     in the breadcrumb, selected and visible (pre-fix: 0 tabs).
 *  2. Create a second scene via "+": its tab appears (inactive —
 *     creation never switches, TASK-537); clicking it activates it;
 *     editing it shows the dirty dot + accessible name.
 *  3. Create a third scene: both tabs render; the dirty dot is
 *     visible on the ACTIVE tab and on the INACTIVE tab.
 *  4. Clicking the inactive tab navigates (dirty guard resolved
 *     by discard) — tabs stay mounted and navigable.
 *  5. Compact viewport (<1280px): the scene tab stays visible
 *     under the default compact Scene tab.
 */
import { expect, Page, test } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { dismissOnboardingIfVisible } from "./helpers/canonical-ui";

const WASM_LOAD_TIMEOUT = 120_000;
const B = "Task454B";
const C = "Task454C";

async function tabLocators(page: Page) {
  return page.locator(
    '[data-testid^="scene-tab-"]:not([data-testid$="-dot"]):not([data-testid="scene-tab-new-btn"]):not([data-testid="scene-tab-delete-btn"])',
  );
}

async function createSceneViaPrompt(page: Page, name: string): Promise<void> {
  await page.locator('[data-testid="scene-tab-new-btn"]').click();
  await page.locator('[data-testid="prompt-dialog-input"]').fill(name);
  await page.locator('[data-testid="prompt-dialog-confirm-btn"]').click();
  await expect(page.locator(`[data-testid="scene-tab-${name}"]`)).toBeVisible({
    timeout: 30_000,
  });
}

async function expectDot(page: Page, sceneId: string, dirty: boolean): Promise<void> {
  await expect
    .poll(async () => page.locator(`[data-testid="scene-tab-${sceneId}-dot"]`).count(), {
      timeout: 15_000,
    })
    .toBe(dirty ? 1 : 0);
}

test.describe("TASK-454 scene tabs anchored to open scenes (E-011)", () => {
  test("active scene always has a tab; two scenes navigate with per-tab dirty", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    await page.setViewportSize({ width: 1920, height: 1080 });
    await page.goto("/?skip-welcome=1");
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    await page.waitForTimeout(1000);
    await dismissOnboardingIfVisible(page);

    // ── 1. Fresh editor: the active (unregistered) scene has a tab ──
    const crumb = page.locator('[data-testid="mode-context-bar-target"]');
    await expect(crumb).toBeVisible({ timeout: 30_000 });
    const activeName = (await crumb.textContent())?.trim() ?? "";
    expect(activeName.length).toBeGreaterThan(0);
    const tabs = await tabLocators(page);
    await expect
      .poll(async () => (await tabLocators(page)).count(), { timeout: 30_000 })
      .toBe(1);
    const activeTab = page.locator('[data-testid="scene-tabs"] .scene-tab[aria-selected="true"]');
    await expect(activeTab).toBeVisible();
    await expect(activeTab).toContainText(activeName);
    // The tab row itself is mounted above the canvas (CenterDock).
    await expect(page.locator('[data-testid="scene-tabs"]')).toBeVisible();
    await expect(page.locator('[data-testid="dock-center"]')).toBeVisible();

    // ── 2. Create B via "+": tab appears INACTIVE (creation never
    //        switches — TASK-537 oracle correction: pre-fix, create
    //        stole the registry current pointer, so B rendered
    //        "active" while the focus still held the boot document,
    //        edits landed in the wrong scene and the boot tab
    //        vanished); click activates it, then edit → dirty. ──
    await createSceneViaPrompt(page, B);
    await page.locator(`[data-testid="scene-tab-${B}"]`).click();
    await expect(page.locator(`[data-testid="scene-tab-${B}"]`)).toHaveAttribute(
      "aria-selected",
      "true",
      { timeout: 20_000 },
    );
    await page.locator('[data-testid="add-entity-btn"]').first().click();
    await page.waitForTimeout(1200);
    await expectDot(page, B, true);
    await expect(page.locator(`[data-testid="scene-tab-${B}"]`)).toHaveAttribute(
      "aria-label",
      `${B}, unsaved changes`,
      { timeout: 15_000 },
    );

    // ── 3. Create C: two navigable tabs; dirty visible active + inactive ──
    await createSceneViaPrompt(page, C);
    await expect
      .poll(async () => (await tabLocators(page)).count(), { timeout: 20_000 })
      .toBe(2);
    // Active tab (B) dirty dot + accessible name.
    await expectDot(page, B, true);
    await expect(page.locator(`[data-testid="scene-tab-${B}"]`)).toHaveAttribute(
      "aria-selected",
      "true",
    );
    // Inactive tab (C, new scene = dirty until first save) dot + name.
    await expectDot(page, C, true);
    await expect(page.locator(`[data-testid="scene-tab-${C}"]`)).toHaveAttribute(
      "aria-label",
      `${C}, unsaved changes`,
      { timeout: 15_000 },
    );
    await expect(page.locator(`[data-testid="scene-tab-${C}"]`)).toHaveAttribute(
      "aria-selected",
      "false",
    );

    // ── 4. Navigate by clicking the inactive tab (guard → discard) ──
    await page.locator(`[data-testid="scene-tab-${C}"]`).click();
    const dialog = page.locator('[data-testid="unsaved-dialog"]');
    const guarded = await dialog
      .waitFor({ state: "visible", timeout: 5_000 })
      .then(() => true)
      .catch(() => false);
    if (guarded) {
      await page.locator('[data-testid="unsaved-discard-btn"]').click();
    }
    await expect(page.locator(`[data-testid="scene-tab-${C}"]`)).toHaveAttribute(
      "aria-selected",
      "true",
      { timeout: 20_000 },
    );
    await expect
      .poll(async () => (await tabLocators(page)).count(), { timeout: 15_000 })
      .toBe(2);

    // ── 5. Compact viewport: tabs visible under the Scene compact tab ──
    await page.setViewportSize({ width: 1000, height: 800 });
    await page.waitForTimeout(1500);
    await expect(page.locator('[data-testid="dock-layout"]')).toHaveAttribute(
      "data-compact",
      "true",
    );
    await expect(page.locator(`[data-testid="scene-tab-${C}"]`)).toBeVisible({
      timeout: 15_000,
    });
    await expect(page.locator(`[data-testid="scene-tab-${B}"]`)).toBeVisible();
  });
});
