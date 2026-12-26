/**
 * TASK-542 — Load on first run (nothing saved yet) must offer the
 * next action, not a raw error.
 *
 * Characterization of the pre-fix route (UX audit /tmp/ux-audit-1
 * shot 67, evidence shot `67-load-surface.png`): clicking Load
 * before anything was ever saved produced the red toast
 * `Load project failed: project.json not found` with no way
 * forward. The Rust `load_project` binding distinguishes that
 * expected absence (`js_exists` guard → exactly
 * `project.json not found`, editor-bevy `lib.rs`) from real load
 * failures, but `handleLoad` collapsed every rejection into the
 * same error toast.
 *
 * Defined behavior (this spec, real WASM + OPFS + GUI Load clicks):
 *  1. First run, Load → the no-saved-project dialog in familiar
 *     language and NO `project.json not found` error toast.
 *     Cancel closes it and leaves the editor untouched.
 *  2. Its "Guardar la escena actual" action enters the existing
 *     save naming modal; after saving, Load loads the project
 *     (no dialog, no error) — the pre-existing happy path,
 *     regression-checked.
 *  3. Its "Abrir ejemplo" action opens the bundled example
 *     through the TASK-538 guarded sample route (a dirty current
 *     scene would first meet the unsaved-changes guard).
 *  4. A corrupt saved project is NOT the empty state: Load keeps
 *     the error toast with its cause and no dialog appears.
 *
 * Run: ./node_modules/.bin/playwright test \
 *   tests/task542-load-no-saved-project.spec.ts \
 *   --config=playwright.task542.config.ts   (port 53152)
 */
import { expect, Page, test } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { dismissOnboardingIfVisible } from "./helpers/canonical-ui";

const WASM_LOAD_TIMEOUT = 120_000;
const SCENE = "Load542";
const DEMO_ENTITY_NAMES = ["Player", "Ground", "Platform", "Coin", "Goal"];
const LOAD_TIMEOUT = 30_000;

async function tabCount(page: Page): Promise<number> {
  return page
    .locator('[data-testid="scene-tabs"] .scene-tab:not(.scene-tab-new-btn)')
    .count();
}

/** The Load control (legacy toolbar position: dispatch, ux-toasts pattern). */
async function clickLoad(page: Page): Promise<void> {
  await page.locator('[data-testid="load-btn"]').first().dispatchEvent("click");
}

async function openFreshEditor(page: Page): Promise<void> {
  await page.setViewportSize({ width: 1600, height: 1000 });
  await page.goto("/?skip-welcome=1");
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.waitForTimeout(1000);
  await dismissOnboardingIfVisible(page);
  await expect.poll(async () => tabCount(page), { timeout: 30_000 }).toBe(1);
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

test.describe("TASK-542 Load with nothing saved yet", () => {
  test("first run: Load shows the empty state with working save action; after saving, Load loads", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    page.setDefaultTimeout(30_000);
    await openFreshEditor(page);

    // The audited first-run click.
    await clickLoad(page);
    const dialog = page.locator('[data-testid="no-saved-project-dialog"]');
    await expect(dialog).toBeVisible({ timeout: 15_000 });
    await expect(dialog).toContainText("No hay proyecto guardado todavía");
    await expect(dialog).toContainText("Guardar la escena actual");
    // No raw error toast in the same beat (the pre-fix surface).
    await page.waitForTimeout(800);
    await expect(page.locator('[data-testid="toast-error"]')).toHaveCount(0);
    await expect(page.locator('[data-testid="toast-stack"]')).not.toContainText(
      "project.json not found",
    );

    // Cancel: dialog closes, editor untouched.
    await page
      .locator('[data-testid="no-saved-project-cancel-btn"]')
      .click();
    await expect(dialog).toBeHidden({ timeout: 15_000 });
    await expect.poll(async () => tabCount(page), { timeout: 15_000 }).toBe(1);

    // The executable next action: save the current scene through
    // the existing naming modal.
    await clickLoad(page);
    await expect(dialog).toBeVisible({ timeout: 15_000 });
    await page.locator('[data-testid="no-saved-project-save-btn"]').click();
    await expect(dialog).toBeHidden({ timeout: 15_000 });
    const saveModal = page.locator('[data-testid="save-scene-modal"]');
    await expect(saveModal).toBeVisible({ timeout: 15_000 });
    await page.locator('[data-testid="save-scene-name-input"]').fill(SCENE);
    await page.locator('[data-testid="save-scene-confirm-btn"]').click();
    await expect(page.locator('[data-testid="toast-success"]')).toContainText(
      `Saved scene "${SCENE}"`,
      { timeout: 20_000 },
    );

    // Regression: with a project saved, Load loads it — the
    // empty-state dialog does not reappear and no error toast
    // fires; the saved scene is the observed active tab.
    await clickLoad(page);
    await expect(
      page.locator(`[data-testid="scene-tab-${SCENE}"]`),
    ).toBeVisible({ timeout: 30_000 });
    await page.waitForTimeout(2_000);
    await expect(dialog).toHaveCount(0);
    await expect(page.locator('[data-testid="toast-error"]')).toHaveCount(0);
  });

  test("first run: the Abrir ejemplo action opens the bundled example through the guarded route", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    page.setDefaultTimeout(30_000);
    await openFreshEditor(page);

    await clickLoad(page);
    const dialog = page.locator('[data-testid="no-saved-project-dialog"]');
    await expect(dialog).toBeVisible({ timeout: 15_000 });
    await page
      .locator('[data-testid="no-saved-project-sample-demo-plataformas-btn"]')
      .click();
    await expect(dialog).toBeHidden({ timeout: 15_000 });

    // TASK-538 guard: a dirty current scene meets the existing
    // unsaved-changes dialog first; resolve it by discarding
    // (nothing here is user work worth keeping in this journey).
    const guard = page.locator('[data-testid="unsaved-dialog"]');
    const guarded = await guard
      .waitFor({ state: "visible", timeout: 4_000 })
      .then(() => true)
      .catch(() => false);
    if (guarded) {
      await page.locator('[data-testid="unsaved-discard-btn"]').click();
    }

    await expectDemoSceneLoaded(page);
    await expect(dialog).toHaveCount(0);
  });

  test("corrupt saved project: Load keeps the error toast with cause, no empty state", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    page.setDefaultTimeout(30_000);
    await openFreshEditor(page);

    // Plant an unreadable-as-JSON project.json in OPFS (the
    // hydrate-spec planting route), then rehydrate the engine
    // mirror so load_project sees it, like other specs do before
    // calling load_project on planted files.
    await page.evaluate(async () => {
      const w = window as any;
      const r = await w.opfs_save_file("project.json", "{not json");
      if (!r?.ok) throw new Error(`plant failed: ${r?.error}`);
      try {
        await w.__editorTest__.rehydrateProjectStore();
      } catch {
        // The mirror re-read may itself reject the corrupt file;
        // load_project's own OPFS read+parse is the surface under
        // test either way.
      }
    });

    await clickLoad(page);
    const toast = page.locator('[data-testid="toast-error"]');
    await expect(toast).toBeVisible({ timeout: 20_000 });
    await expect(toast).toContainText("Load project failed");
    await page.waitForTimeout(1_000);
    await expect(
      page.locator('[data-testid="no-saved-project-dialog"]'),
    ).toHaveCount(0);
  });
});
