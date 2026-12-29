/**
 * TASK-444 — Scene navigation & accessible dirty protection.
 *
 * Real-UI journey (bridge reads only for state assertions):
 *  1. Two scenes created via the "+" prompt mount as tabs and can
 *     be navigated by clicking the tab.
 *  2. Dirty is per-scene: editing A marks only A's dot; editing B
 *     marks only B's dot (no contamination across tabs).
 *  3. Switch guard: clicking another tab with unsaved changes
 *     opens the real UnsavedChangesDialog; Cancel keeps the
 *     current scene, its entities and its dirty dot.
 *  4. Delete guard: right-click ▸ Delete on a dirty scene opens
 *     the real confirmation; Cancel keeps scene + changes.
 *  5. Keyboard: tabs are focusable and Enter activates them
 *     (the same guard fires); the dirty state is in the tab's
 *     accessible name, not only in the coloured dot.
 *  6. Single-scene policy (explicit): with one scene left the
 *     Delete action is present but disabled with its reason, and
 *     the backend LAST_SCENE guard still rejects the deletion —
 *     zero scenes is unreachable.
 */
import { expect, Page, test } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import {
  dismissOnboardingIfVisible,
  saveSceneViaUi,
} from "./helpers/canonical-ui";

const WASM_LOAD_TIMEOUT = 120_000;
const A = "Task444A";
const B = "Task444B";

async function createSceneViaPrompt(page: Page, name: string): Promise<void> {
  await page.locator('[data-testid="scene-tab-new-btn"]').click();
  await page.locator('[data-testid="prompt-dialog-input"]').fill(name);
  await page.locator('[data-testid="prompt-dialog-confirm-btn"]').click();
  await expect(page.locator(`[data-testid="scene-tab-${name}"]`)).toBeVisible({
    timeout: 30_000,
  });
}

async function dotCount(page: Page, sceneId: string): Promise<number> {
  return page.locator(`[data-testid="scene-tab-${sceneId}-dot"]`).count();
}

async function expectDot(
  page: Page,
  sceneId: string,
  dirty: boolean,
): Promise<void> {
  await expect
    .poll(async () => dotCount(page, sceneId), { timeout: 15_000 })
    .toBe(dirty ? 1 : 0);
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

/** Dismiss visible toasts so the save helper's success locator stays unique. */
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

async function addEntityViaUi(page: Page): Promise<void> {
  await page.locator('[data-testid="add-entity-btn"]').first().click();
  await page.waitForTimeout(800);
}

async function hierarchyText(page: Page): Promise<string> {
  return page.evaluate(() =>
    Array.from(document.querySelectorAll('[data-testid^="hierarchy-entity-"]'))
      .map((e) => e.textContent ?? "")
      .join(" | "),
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

test.describe("TASK-444 scene navigation & dirty protection", () => {
  test("tabs navigate, dirty stays per-scene, guards cancel safely, single-scene policy explicit", async ({
    page,
  }) => {
    test.setTimeout(900_000);
    await page.setViewportSize({ width: 1920, height: 1080 });
    await page.goto("/?skip-welcome=1");
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    await page.waitForTimeout(1000);
    await dismissOnboardingIfVisible(page);

    // ── 1. Create two scenes via UI; both tabs mount; navigate ──
    await createSceneViaPrompt(page, A);
    await createSceneViaPrompt(page, B);
    await expect(page.locator(`[data-testid="scene-tab-${A}"]`)).toBeVisible();
    await expect(page.locator(`[data-testid="scene-tab-${B}"]`)).toBeVisible();

    // TASK-573: creating B activates it, and a never-persisted A is
    // born dirty, so the activation already opened the unsaved guard.
    // Cancel keeps A current and its state untouched (no second tab
    // click: the dialog overlay would intercept it).
    await expect(page.locator('[data-testid="unsaved-dialog"]')).toBeVisible({
      timeout: 15_000,
    });
    await page.locator('[data-testid="unsaved-cancel-btn"]').click();
    await expect(page.locator('[data-testid="unsaved-dialog"]')).toHaveCount(
      0,
      {
        timeout: 15_000,
      },
    );
    await expectCurrentScene(page, A);

    // A never-persisted scene is born dirty (baseline differs), so
    // save both scenes first; isolation is then measured from clean.
    await saveSceneViaUi(page, A);
    await dismissToasts(page);
    await expectDot(page, A, false);
    await page.locator(`[data-testid="scene-tab-${B}"]`).click();
    await expectCurrentScene(page, B);
    await saveSceneViaUi(page, B);
    await dismissToasts(page);
    await expectDot(page, B, false);
    await page.locator(`[data-testid="scene-tab-${A}"]`).click();
    await expectCurrentScene(page, A);
    await expectDot(page, A, false);
    await expectDot(page, B, false);

    // ── 2. Dirty is per-scene (A edited: only A dotted) ──
    await addEntityViaUi(page);
    await expectDot(page, A, true);
    await expectDot(page, B, false);
    const entityOnA = await hierarchyText(page);
    expect(entityOnA.length).toBeGreaterThan(0);

    // ── 3. Switch guard: Cancel conserves scene + changes ──
    await page.locator(`[data-testid="scene-tab-${B}"]`).click();
    await expect(page.locator('[data-testid="unsaved-dialog"]')).toBeVisible({
      timeout: 15_000,
    });
    await page.locator('[data-testid="unsaved-cancel-btn"]').click();
    await expect(page.locator('[data-testid="unsaved-dialog"]')).toHaveCount(
      0,
      {
        timeout: 15_000,
      },
    );
    await expectCurrentScene(page, A);
    await expect
      .poll(() => hierarchyText(page), { timeout: 15_000 })
      .toBe(entityOnA);
    await expectDot(page, A, true);
    await expectDot(page, B, false);

    // ── 4. Delete guard (dirty): Cancel conserves scene + changes ──
    await page
      .locator(`[data-testid="scene-tab-${A}"]`)
      .click({ button: "right" });
    const deleteBtn = page.locator('[data-testid="scene-tab-delete-btn"]');
    await expect(deleteBtn).toBeVisible({ timeout: 10_000 });
    await expect(deleteBtn).toBeEnabled();
    await deleteBtn.click();
    // The wrapper has no box of its own; the dialog inside is the visible surface.
    await expect(page.locator('[data-testid="confirm-dialog"]')).toBeVisible({
      timeout: 10_000,
    });
    await page.locator('[data-testid="confirm-dialog-cancel-btn"]').click();
    await expect(
      page.locator('[data-testid="scene-delete-dirty-confirm"]'),
    ).toHaveCount(0, { timeout: 10_000 });
    await expect(page.locator(`[data-testid="scene-tab-${A}"]`)).toBeVisible();
    await expect
      .poll(() => hierarchyText(page), { timeout: 15_000 })
      .toBe(entityOnA);
    await expectDot(page, A, true);

    // ── 5. Keyboard: focus B tab, Enter activates (guard fires) ──
    const tabB = page.locator(`[data-testid="scene-tab-${B}"]`);
    await tabB.focus();
    await expect
      .poll(() =>
        page.evaluate(
          () => document.activeElement?.getAttribute("data-testid") ?? null,
        ),
      )
      .toBe(`scene-tab-${B}`);
    await expect(tabB).toHaveAttribute("aria-selected", "false");
    // Dirty state must be in the accessible name, not colour-only.
    await expect(
      page.locator(`[data-testid="scene-tab-${A}"]`),
    ).toHaveAttribute("aria-label", /unsaved/i);
    await page.keyboard.press("Enter");
    await expect(page.locator('[data-testid="unsaved-dialog"]')).toBeVisible({
      timeout: 15_000,
    });
    await page.locator('[data-testid="unsaved-cancel-btn"]').click();
    await expect(page.locator('[data-testid="unsaved-dialog"]')).toHaveCount(
      0,
      {
        timeout: 15_000,
      },
    );
    await expectCurrentScene(page, A);

    // Keyboard context menu (ContextMenu key; F10 is taken by the
    // app's World Workspace shortcut) reaches the same delete guard.
    await page.locator(`[data-testid="scene-tab-${A}"]`).focus();
    await page.keyboard.press("ContextMenu");
    await expect(deleteBtn).toBeVisible({ timeout: 10_000 });
    await deleteBtn.click();
    await expect(page.locator('[data-testid="confirm-dialog"]')).toBeVisible({
      timeout: 10_000,
    });
    await page.locator('[data-testid="confirm-dialog-cancel-btn"]').click();
    await expect(
      page.locator('[data-testid="scene-delete-dirty-confirm"]'),
    ).toHaveCount(0, { timeout: 10_000 });
    await expect(page.locator(`[data-testid="scene-tab-${A}"]`)).toBeVisible();
    await expect
      .poll(() => hierarchyText(page), { timeout: 15_000 })
      .toBe(entityOnA);

    // ── 6. Save A, navigate clean to B, edit B: only B dotted ──
    await saveSceneViaUi(page, A);
    await dismissToasts(page);
    await expectDot(page, A, false);
    await page.locator(`[data-testid="scene-tab-${B}"]`).click();
    await expect(page.locator('[data-testid="unsaved-dialog"]')).toHaveCount(
      0,
      {
        timeout: 10_000,
      },
    );
    await expectCurrentScene(page, B);
    await addEntityViaUi(page);
    await expectDot(page, B, true);
    await expectDot(page, A, false);

    // Back on A through the guard (Discard B): A clean, saved entity kept.
    await clickTabDiscardingIfGuarded(page, A);
    await expectDot(page, A, false);
    expect(await hierarchyText(page)).toContain(
      entityOnA.split(" | ")[0].trim().split(" ")[0],
    );

    // ── 7. Single-scene policy: explicit, disabled, backend-guarded ──
    // Delete every other scene through the UI until one remains.
    for (let i = 0; i < 12; i++) {
      const tabs = await page
        .locator(
          '[data-testid="scene-tabs"] .scene-tab:not(.scene-tab-new-btn)',
        )
        .count();
      if (tabs <= 1) break;
      const target = await page.evaluate(() => {
        const els = Array.from(
          document.querySelectorAll('[data-testid="scene-tabs"] .scene-tab'),
        );
        const el = els.find((e) => !e.classList.contains("active")) ?? els[0];
        return el?.getAttribute("data-testid") ?? null;
      });
      if (!target) break;
      await page
        .locator(`[data-testid="${target}"]`)
        .click({ button: "right" });
      const del = page.locator('[data-testid="scene-tab-delete-btn"]');
      await expect(del).toBeVisible({ timeout: 10_000 });
      await del.click();
      const confirm = page.locator('[data-testid="confirm-dialog"]');
      const needsConfirm = await confirm
        .waitFor({ state: "visible", timeout: 3_000 })
        .then(() => true)
        .catch(() => false);
      if (needsConfirm) {
        await page
          .locator('[data-testid="confirm-dialog-confirm-btn"]')
          .click();
      }
      await page.waitForTimeout(600);
    }
    const remaining = await page
      .locator('[data-testid="scene-tabs"] .scene-tab:not(.scene-tab-new-btn)')
      .count();
    expect(remaining).toBe(1);

    const soleId = await page.evaluate(() =>
      document
        .querySelector('[data-testid="scene-tabs"] .scene-tab')
        ?.getAttribute("data-testid"),
    );
    expect(soleId).toBeTruthy();
    await page.locator(`[data-testid="${soleId}"]`).click({ button: "right" });
    const soleDelete = page.locator('[data-testid="scene-tab-delete-btn"]');
    // Explicit policy: the action is discoverable but disabled, with
    // the reason attached — not silently absent.
    await expect(soleDelete).toBeVisible({ timeout: 10_000 });
    await expect(soleDelete).toBeDisabled();
    const reason = `${await soleDelete.getAttribute("title")} ${await soleDelete.innerText()}`;
    expect(reason.toLowerCase()).toContain("last");
    await page.keyboard.press("Escape");
    await page
      .locator('[data-testid="scene-tabs"]')
      .click({ position: { x: 5, y: 5 } })
      .catch(() => {});

    // Backend guard intact: deleting the sole scene is rejected and
    // the registry keeps exactly that one scene.
    const soleSceneId = soleId!.replace("scene-tab-", "");
    const after = await page.evaluate(async (id: string) => {
      const w = window as any;
      let rejected = false;
      try {
        await w.__editorTest__.scene_delete(id);
      } catch {
        rejected = true;
      }
      return {
        rejected,
        scenes: (w.__editorTest__.list_scenes_extended() as any[]).map(
          (s) => s.id,
        ),
      };
    }, soleSceneId);
    expect(after.rejected).toBe(true);
    expect(after.scenes).toEqual([soleSceneId]);
  });
});
