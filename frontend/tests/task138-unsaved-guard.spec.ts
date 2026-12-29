/**
 * TASK-138 — Unsaved-changes guard semantics (D137-A/B/C).
 *
 * Real-UI journey (no bridge mutations for the behaviour under
 * test; bridge reads only for state assertions):
 *  1. Create scene Task138A via the "+" prompt, add + rename an
 *     entity via UI → tab dot AND mode-bar ● both dirty.
 *  2. Save via the File ▸ Save modal → both indicators clean.
 *  3. Add a second entity, create Task138B, switch to B →
 *     UnsavedChangesDialog; Discard → back on A the hierarchy
 *     matches the saved state (second entity gone).
 *  4. Add a third entity, switch to B, Save from the guard →
 *     lands on B and A's tab still reads "Task138A" (no rename
 *     to "Default Scene"); back on A both saved entities remain.
 *
 * Screenshots go to $TASK138_OUT (default /tmp/ux-fix-138).
 */
import { expect, Page, test } from "@playwright/test";
import * as fs from "fs";
import * as path from "path";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import {
  dismissOnboardingIfVisible,
  openMenu,
  saveSceneViaUi,
} from "./helpers/canonical-ui";

const OUT = process.env.TASK138_OUT ?? "/tmp/ux-fix-138";
const WASM_LOAD_TIMEOUT = 120_000;
const A = "Task138A";
const B = "Task138B";

async function shot(page: Page, name: string): Promise<void> {
  fs.mkdirSync(OUT, { recursive: true });
  await page.screenshot({ path: path.join(OUT, `${name}.png`) });
}

async function entitiesText(page: Page): Promise<string> {
  return page.evaluate(() =>
    Array.from(document.querySelectorAll('[data-testid^="hierarchy-entity-"]'))
      .map((e) => e.textContent ?? "")
      .join(" | "),
  );
}

async function indicators(page: Page, sceneId: string) {
  const modebar = (
    await page
      .locator('[data-testid="mode-context-bar-dirty"]')
      .first()
      .innerText()
      .catch(() => "?")
  ).trim();
  const dot =
    (await page.locator(`[data-testid="scene-tab-${sceneId}-dot"]`).count()) >
    0;
  const statusDot = await page
    .locator('[data-testid="status-bar-dirty"]')
    .getAttribute("data-state")
    .catch(() => "?");
  return { modebar, dot, status: statusDot };
}

async function expectIndicators(
  page: Page,
  sceneId: string,
  dirty: boolean,
): Promise<void> {
  const expected = {
    modebar: dirty ? "●" : "○",
    dot: dirty,
    status: dirty ? "dirty" : "saved",
  };
  await expect
    .poll(async () => indicators(page, sceneId), { timeout: 15_000 })
    .toEqual(expected);
}

async function createSceneViaPrompt(page: Page, name: string): Promise<void> {
  await page.locator('[data-testid="scene-tab-new-btn"]').click();
  await page.locator('[data-testid="prompt-dialog-input"]').fill(name);
  await page.locator('[data-testid="prompt-dialog-confirm-btn"]').click();
  await expect(page.locator(`[data-testid="scene-tab-${name}"]`)).toBeVisible({
    timeout: 30_000,
  });
}

async function addEntityViaUi(page: Page): Promise<void> {
  await page.locator('[data-testid="add-entity-btn"]').first().click();
  await page.waitForTimeout(800);
}

async function renameNewEntityViaUi(
  page: Page,
  newName: string,
  rowText: string,
): Promise<void> {
  const row = page
    .locator('[data-testid^="hierarchy-entity-"]')
    .filter({ hasText: rowText })
    .first();
  await row.locator(".name").dblclick({ timeout: 10_000 });
  await page
    .locator('[data-testid="hierarchy-rename-input"]')
    .first()
    .fill(newName);
  await page.keyboard.press("Enter");
  await page.waitForTimeout(700);
}

test.describe("TASK-138 unsaved guard semantics", { tag: ["@full"] }, () => {
  test("discard really discards, guard-save keeps name, indicators agree", async ({
    page,
  }) => {
    test.setTimeout(900_000);
    await page.setViewportSize({ width: 1920, height: 1080 });
    await page.goto("/?skip-welcome=1");
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    await page.waitForTimeout(1000);
    await dismissOnboardingIfVisible(page);

    // 1. Create A, add + rename entity through the UI.
    await createSceneViaPrompt(page, A);
    await addEntityViaUi(page);
    await renameNewEntityViaUi(page, "Task138Saved", "Entity");
    await expect.poll(() => entitiesText(page)).toContain("Task138Saved");
    await expectIndicators(page, A, true);
    await shot(page, "01-dirty-after-edit");

    // 2. Save via the modal → both indicators clean.
    await saveSceneViaUi(page, A);
    await expectIndicators(page, A, false);
    await shot(page, "02-after-modal-save");

    // 3. Post-save edit (second entity), create B, switch with Discard.
    await addEntityViaUi(page);
    const afterSecond = await entitiesText(page);
    expect(afterSecond).toContain("Task138Saved");
    await expectIndicators(page, A, true);
    await createSceneViaPrompt(page, B);

    // TASK-573: creating from the dialog activates the new tab, so with
    // A dirty the activation already opened the unsaved-changes guard.
    // No second tab click: the dialog overlay would intercept it.
    await expect(page.locator('[data-testid="unsaved-dialog"]')).toBeVisible({
      timeout: 15_000,
    });
    await shot(page, "03-guard-dialog");
    await expectIndicators(page, A, true);

    await page.locator('[data-testid="unsaved-discard-btn"]').click();
    await expect(page.locator('[data-testid="unsaved-dialog"]')).toHaveCount(
      0,
      { timeout: 15_000 },
    );
    await expect(
      page.locator('[data-testid="mode-context-bar-target"]'),
    ).toContainText(B);
    // B was never saved: both indicators agree it is dirty.
    await expectIndicators(page, B, true);
    await shot(page, "04-after-discard-on-B");

    // Back to A (B's own never-saved guard fires; Discard B's
    // creation-only state, which loses nothing).
    await page.locator(`[data-testid="scene-tab-${A}"]`).click();
    await expect(page.locator('[data-testid="unsaved-dialog"]')).toBeVisible({
      timeout: 15_000,
    });
    await page.locator('[data-testid="unsaved-discard-btn"]').click();
    await expect(
      page.locator('[data-testid="mode-context-bar-target"]'),
    ).toContainText(A);

    // D137-A: hierarchy on A matches the saved state exactly.
    await expect.poll(() => entitiesText(page)).toContain("Task138Saved");
    const afterDiscard = await entitiesText(page);
    expect(afterDiscard).not.toContain("Entity 1");
    await expectIndicators(page, A, false);
    await shot(page, "05-back-on-A-after-discard");

    // 4. Guard-save keeps the scene name (D137-B).
    await addEntityViaUi(page);
    await renameNewEntityViaUi(page, "Task138Third", "Entity");
    await expect.poll(() => entitiesText(page)).toContain("Task138Third");
    await expectIndicators(page, A, true);

    await page.locator(`[data-testid="scene-tab-${B}"]`).click();
    await expect(page.locator('[data-testid="unsaved-dialog"]')).toBeVisible({
      timeout: 15_000,
    });
    await page.locator('[data-testid="unsaved-save-btn"]').click();
    await expect(
      page.locator('[data-testid="mode-context-bar-target"]'),
    ).toContainText(B, { timeout: 20_000 });
    await shot(page, "06-after-guard-save");

    const tabText = (
      await page.locator(`[data-testid="scene-tab-${A}"]`).innerText()
    ).trim();
    expect(tabText).toBe(A);
    const names = await page.evaluate(() =>
      (window as any).__editorTest__.list_scenes_extended()
        .map((s: any) => s.name)
        .sort(),
    );
    expect(names).toContain(A);
    expect(names).not.toContain("Default Scene");

    // Back on A (discard B's never-saved guard again): both saved
    // entities present, indicators clean.
    await page.locator(`[data-testid="scene-tab-${A}"]`).click();
    await expect(page.locator('[data-testid="unsaved-dialog"]')).toBeVisible({
      timeout: 15_000,
    });
    await page.locator('[data-testid="unsaved-discard-btn"]').click();
    await expect(
      page.locator('[data-testid="mode-context-bar-target"]'),
    ).toContainText(A);
    const finalText = await entitiesText(page);
    expect(finalText).toContain("Task138Saved");
    expect(finalText).toContain("Task138Third");
    await expectIndicators(page, A, false);
    await shot(page, "07-final-on-A");

    // Menu surface sanity: File menu opens (helper exercised save).
    const dd = await openMenu(page, "file");
    await expect(dd).toBeVisible();
    await page.keyboard.press("Escape");
  });
});
