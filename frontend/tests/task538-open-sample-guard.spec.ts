/**
 * TASK-538 — Open Sample must not silently discard a dirty scene.
 *
 * Characterization of the pre-fix route (UX audit /tmp/ux-audit-1
 * shots 51-52): with unsaved changes, File → "Open Demo-Plataformas
 * Example" mounted the sample and ran load_project without any
 * dialog, discarding the edited document. `handleOpenSample` never
 * passed through the UnsavedChangesDialog gate that scene-tab
 * switches use (PendingSwitch + handleSaveAndSwitch /
 * handleDiscardAndSwitch / handleCancelSwitch).
 *
 * Defined behavior (this spec, real WASM + OPFS + GUI menu clicks):
 *  1. Dirty document → Open Sample asks (same unsaved-dialog).
 *     Cancel keeps the document, its entity and its dirty dot;
 *     focus leaves the (gone) dialog back on <body> — the menu
 *     opener unmounts on select, so the dialog's restore-to-opener
 *     contract lands on body (shared component behavior).
 *  2. Dirty → Save: the TASK-504 receipt save persists the work
 *     first, then the example opens; switching back shows the
 *     entity still there and the dirty dot gone.
 *  3. Dirty → Discard: the example opens without saving; switching
 *     back shows the scene reverted to its (empty) baseline.
 *  4. Clean document → Open Sample opens directly, no dialog.
 *
 * Run: ./node_modules/.bin/playwright test \
 *   tests/task538-open-sample-guard.spec.ts \
 *   --config=playwright.task538.config.ts   (port 53138)
 */
import { expect, Page, test } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { dismissOnboardingIfVisible } from "./helpers/canonical-ui";

const WASM_LOAD_TIMEOUT = 120_000;
const SCENE = "Guard538";
const DEMO_ENTITY_NAMES = ["Player", "Ground", "Platform", "Coin", "Goal"];
const LOAD_TIMEOUT = 30_000;

async function tabCount(page: Page): Promise<number> {
  return page
    .locator('[data-testid="scene-tabs"] .scene-tab:not(.scene-tab-new-btn)')
    .count();
}

async function hierarchyCount(page: Page): Promise<number> {
  return page.locator('[data-testid^="hierarchy-entity-"]').count();
}

async function expectHierarchy(page: Page, n: number): Promise<void> {
  await expect
    .poll(async () => hierarchyCount(page), { timeout: 20_000 })
    .toBe(n);
}

function activeDirtyDot(page: Page) {
  return page.locator(
    '[data-testid="scene-tabs"] .scene-tab.active .scene-tab-dirty-dot',
  );
}

async function snapshot(page: Page): Promise<{
  name: string;
  scene_id: string;
  entities: Array<{ name?: string; id?: string }>;
}> {
  return page.evaluate(async () => {
    const w = window as any;
    const raw = w.__editorTest__.get_scene_snapshot();
    return typeof raw === "string" ? JSON.parse(raw) : raw;
  });
}

async function openFreshEditor(page: Page): Promise<void> {
  await page.setViewportSize({ width: 1600, height: 1000 });
  await page.goto("/?skip-welcome=1");
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.waitForTimeout(1000);
  await dismissOnboardingIfVisible(page);
  await expect.poll(async () => tabCount(page), { timeout: 30_000 }).toBe(1);
}

async function createSceneViaPrompt(page: Page, name: string): Promise<void> {
  await page.locator('[data-testid="scene-tab-new-btn"]').click();
  await page.locator('[data-testid="prompt-dialog-input"]').fill(name);
  await page.locator('[data-testid="prompt-dialog-confirm-btn"]').click();
  await expect(page.locator(`[data-testid="scene-tab-${name}"]`)).toBeVisible({
    timeout: 30_000,
  });
}

async function expectCurrentScene(page: Page, name: string): Promise<void> {
  await expect(
    page.locator('[data-testid="mode-context-bar-target"]'),
  ).toContainText(name, { timeout: 20_000 });
  await expect(page.locator(`[data-testid="scene-tab-${name}"]`)).toHaveClass(
    /active/,
    { timeout: 20_000 },
  );
}

/** Click a tab; resolve a possible unsaved guard by discarding. */
async function clickTabDiscardingIfGuarded(
  page: Page,
  name: string,
): Promise<void> {
  await page.locator(`[data-testid="scene-tab-${name}"]`).click();
  const dialog = page.locator('[data-testid="unsaved-dialog"]');
  const guarded = await dialog
    .waitFor({ state: "visible", timeout: 4_000 })
    .then(() => true)
    .catch(() => false);
  if (guarded) {
    await page.locator('[data-testid="unsaved-discard-btn"]').click();
  }
  await expectCurrentScene(page, name);
}

async function addEntity(page: Page): Promise<void> {
  await page.locator('[data-testid="add-entity-btn"]').first().click();
  await page.waitForTimeout(1200);
}

/** File → "Open Demo-Plataformas Example" (the audited route). */
async function openDemoPlataformas(page: Page): Promise<void> {
  await page.locator('[data-testid="menu-file"] .menu-trigger').click();
  await page.locator('[data-testid="open-demo-plataformas-btn"]').click();
}

/** The demo scene (5 entities) is loaded in the Hierarchy panel. */
async function expectDemoSceneLoaded(page: Page): Promise<void> {
  const panel = page.locator('[data-testid="hierarchy-panel"]');
  await expect(panel).toBeVisible({ timeout: LOAD_TIMEOUT });
  for (const name of DEMO_ENTITY_NAMES) {
    await expect(panel).toContainText(name, { timeout: LOAD_TIMEOUT });
  }
  const rows = page.locator(
    '[data-testid^="hierarchy-entity-"]:not([data-testid^="hierarchy-entity-input-"])',
  );
  await expect(rows).toHaveCount(DEMO_ENTITY_NAMES.length, {
    timeout: LOAD_TIMEOUT,
  });
}

/**
 * Fresh editor + a registered scene holding one unsaved entity:
 * the exact dirty state the audit captured before bypassing.
 */
async function bootDirtyScene(page: Page): Promise<void> {
  await openFreshEditor(page);
  await createSceneViaPrompt(page, SCENE);
  await clickTabDiscardingIfGuarded(page, SCENE);
  expect((await snapshot(page)).name).toBe(SCENE);
  await expectHierarchy(page, 0);
  await addEntity(page);
  await expectHierarchy(page, 1);
  await expect(activeDirtyDot(page)).toBeVisible({ timeout: 20_000 });
}

/**
 * Fresh editor + the same registered scene, clean. A freshly
 * created + switched scene is stamped dirty (logState
 * {dirty:true, size:0} — probe TASK-538), so clean is only reached
 * through a receipt-confirmed save (Ctrl+S), exactly like a user
 * saving an untouched scene.
 */
async function bootCleanScene(page: Page): Promise<void> {
  await openFreshEditor(page);
  await createSceneViaPrompt(page, SCENE);
  await clickTabDiscardingIfGuarded(page, SCENE);
  expect((await snapshot(page)).name).toBe(SCENE);
  await expectHierarchy(page, 0);
  await page.keyboard.press("Control+s");
  await expect(page.locator('[data-testid="toast-success"]')).toContainText(
    `Saved scene "${SCENE}"`,
    { timeout: 20_000 },
  );
  await expectHierarchy(page, 0);
  await expect(activeDirtyDot(page)).toHaveCount(0);
}

test.describe("TASK-538 Open Sample dirty guard", () => {
  test("dirty → Open Sample asks; Cancel keeps document, dirty and focus", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    page.setDefaultTimeout(30_000);
    await bootDirtyScene(page);
    const before = await snapshot(page);
    expect(before.name).toBe(SCENE);
    expect(before.entities).toHaveLength(1);

    await openDemoPlataformas(page);
    const dialog = page.locator('[data-testid="unsaved-dialog"]');
    await expect(dialog).toBeVisible({ timeout: 15_000 });
    await expect(dialog).toContainText(SCENE);

    await page.locator('[data-testid="unsaved-cancel-btn"]').click();
    await expect(dialog).toBeHidden({ timeout: 15_000 });

    // Document and dirty state untouched.
    const after = await snapshot(page);
    expect(after.name).toBe(SCENE);
    expect(after.entities).toHaveLength(1);
    await expectHierarchy(page, 1);
    await expect(activeDirtyDot(page)).toBeVisible({ timeout: 20_000 });

    // Focus is out of the dialog: the menu opener unmounted on
    // select, so the shared restore-to-opener contract lands on
    // <body> (never stranded on the dead Cancel button).
    await expect
      .poll(
        async () =>
          page.evaluate(() => document.activeElement === document.body),
        { timeout: 10_000 },
      )
      .toBe(true);
  });

  test("dirty → Open Sample → Save persists the work, then opens the example", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    page.setDefaultTimeout(30_000);
    await bootDirtyScene(page);

    await openDemoPlataformas(page);
    await expect(page.locator('[data-testid="unsaved-dialog"]')).toBeVisible({
      timeout: 15_000,
    });
    await page.locator('[data-testid="unsaved-save-btn"]').click();

    // Receipt-confirmed save first…
    await expect(page.locator('[data-testid="toast-success"]')).toContainText(
      `Saved scene "${SCENE}"`,
      { timeout: 20_000 },
    );
    // …then the example mounts.
    await expectDemoSceneLoaded(page);
    await expect(page.locator('[data-testid="unsaved-dialog"]')).toHaveCount(0);

    // Prior work persisted: back on the scene, entity present, clean.
    await page.locator(`[data-testid="scene-tab-${SCENE}"]`).click();
    await expectCurrentScene(page, SCENE);
    await expectHierarchy(page, 1);
    const snap = await snapshot(page);
    expect(snap.name).toBe(SCENE);
    expect(snap.entities).toHaveLength(1);
    await expect(activeDirtyDot(page)).toHaveCount(0);
  });

  test("dirty → Open Sample → Discard opens the example without saving", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    page.setDefaultTimeout(30_000);
    await bootDirtyScene(page);

    await openDemoPlataformas(page);
    await expect(page.locator('[data-testid="unsaved-dialog"]')).toBeVisible({
      timeout: 15_000,
    });
    await page.locator('[data-testid="unsaved-discard-btn"]').click();

    await expectDemoSceneLoaded(page);
    await expect(page.locator('[data-testid="unsaved-dialog"]')).toHaveCount(0);

    // Nothing was saved: the scene reverted to its empty baseline.
    // Switch-back resolves a possible guard by discarding: after
    // the Discard+load_project sequence the demo focus log is
    // stamped dirty with size 0 (probe TASK-538: logState
    // {dirty:true,size:0}, dialog "Scene DemoPlataformas has
    // unsaved changes") — a pre-existing load stamp on the sample,
    // not user work; discarding it loses nothing and the oracle
    // below still verifies Guard538's own contents.
    await clickTabDiscardingIfGuarded(page, SCENE);
    await expectHierarchy(page, 0);
    const snap = await snapshot(page);
    expect(snap.name).toBe(SCENE);
    expect(snap.entities).toHaveLength(0);
  });

  test("clean → Open Sample opens directly, no dialog", async ({ page }) => {
    test.setTimeout(600_000);
    page.setDefaultTimeout(30_000);
    await bootCleanScene(page);

    await openDemoPlataformas(page);
    await page.waitForTimeout(1000);
    await expect(page.locator('[data-testid="unsaved-dialog"]')).toHaveCount(0);
    await expectDemoSceneLoaded(page);
  });
});
