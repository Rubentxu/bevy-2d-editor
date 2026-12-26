/**
 * TASK-504 (R12-A) — save confirms over the PERSISTED receipt;
 * saving one scene never reloads the others.
 *
 * Characterization of the pre-fix paths (code-read at HEAD):
 * - Rust `save_scene` took a snapshot, awaited OPFS, then stamped
 *   the name into and `mark_active_saved` on WHATEVER scene was
 *   focused at landing time — no identity/revision comparison.
 * - Frontend `saveSceneByName` then ran `load_project`, which
 *   rebuilt EVERY registry entry from disk with `OperationLog::
 *   new_const()` (clean baselines, empty histories) and replaced
 *   the focused document — discarding another tab's in-flight
 *   draft/history and this scene's post-snapshot edits. The
 *   divergent guard routes (`handleSaveAndSwitch` registered
 *   branch, `handleSaveSceneInPlace`) called raw `save_scene`
 *   with no confirmation at all.
 *
 * Defined behavior (this spec, real WASM + OPFS + UI):
 *  1. Two registered tabs; Beta carries a dirty draft + history
 *     while Alpha is saved via Ctrl+S: Alpha confirms clean by
 *     receipt, Beta KEEPS its dirty dot, its draft entities and
 *     its Undo history. (Tab switches that the UI dirty-guard
 *     would force through Save/Discard are driven through the
 *     test bridge `scene_switch_commit` — exactly the
 *     registry-level state `load_project` used to clobber.)
 *  2. Edit dispatched while the save write is in flight: the
 *     receipt reports `focusState: "advanced"`, the draft stays
 *     dirty (never marked saved), and OPFS holds the pre-edit
 *     snapshot (verified by page reload).
 *  3. Reopen after reload: persisted documents/revision verify;
 *     the never-saved draft entity is absent from disk state.
 *
 * Run: ./node_modules/.bin/playwright test \
 *   tests/task504-save-receipt.spec.ts \
 *   --config=playwright.task504.config.ts   (port 53104)
 */
import { expect, Page, test } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { dismissOnboardingIfVisible } from "./helpers/canonical-ui";

const WASM_LOAD_TIMEOUT = 120_000;
const ALPHA = "Alpha504";
const BETA = "Beta504";
const GAMMA = "Gamma504";
const DURING_ID = "task504-during-save";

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

async function registryIds(page: Page): Promise<string[]> {
  return page.evaluate(async () => {
    const w = window as any;
    return (w.__editorTest__.list_scenes_extended() as any[]).map(
      (s) => s.id,
    );
  });
}

async function snapshot(page: Page): Promise<{
  name: string;
  scene_id: string;
  entities: Array<{ id: string }>;
}> {
  return page.evaluate(async () => {
    const w = window as any;
    const raw = w.__editorTest__.get_scene_snapshot();
    return typeof raw === "string" ? JSON.parse(raw) : raw;
  });
}

async function addEntity(page: Page): Promise<void> {
  await page.locator('[data-testid="add-entity-btn"]').first().click();
  await page.waitForTimeout(1200);
}

/** Registry-level switch (Rust swap), bypassing the UI dirty guard. */
async function bridgeSwitch(page: Page, id: string): Promise<void> {
  await page.evaluate(async (target) => {
    const w = window as any;
    await w.__editorTest__.scene_switch_commit(target);
  }, id);
  await page.waitForTimeout(1200);
}

async function bridgeUndo(page: Page): Promise<void> {
  await page.evaluate(async () => {
    const w = window as any;
    w.__editorTest__.undo();
  });
  await page.waitForTimeout(1200);
}

async function openFreshEditor(page: Page): Promise<void> {
  await page.setViewportSize({ width: 1920, height: 1080 });
  await page.goto("/?skip-welcome=1");
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.waitForTimeout(1000);
  await dismissOnboardingIfVisible(page);
  await expect.poll(async () => tabCount(page), { timeout: 30_000 }).toBe(1);
}

async function reloadEditor(page: Page, expectedTabs: number): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.waitForTimeout(1000);
  await dismissOnboardingIfVisible(page);
  await expect
    .poll(async () => tabCount(page), { timeout: 30_000 })
    .toBe(expectedTabs);
}

async function saveViaModal(page: Page, name: string): Promise<void> {
  await page.locator('[data-testid="save-scene-name-input"]').fill(name);
  await page.locator('[data-testid="save-scene-confirm-btn"]').click();
  await expect(page.locator('[data-testid="toast-success"]')).toContainText(
    `Saved scene "${name}"`,
    { timeout: 20_000 },
  );
}

async function saveViaCtrlS(page: Page, name: string): Promise<void> {
  await page.keyboard.press("Control+s");
  await expect(page.locator('[data-testid="toast-success"]')).toContainText(
    `Saved scene "${name}"`,
    { timeout: 20_000 },
  );
}

test.describe("TASK-504 save receipt without reloading other scenes (R12-A)", () => {
  test("saving Alpha preserves Beta draft, dirty dot and Undo history; reopen verifies persisted docs", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    page.setDefaultTimeout(30_000);
    await openFreshEditor(page);

    // Alpha504: one entity, first save via naming modal.
    await addEntity(page);
    await page.keyboard.press("Control+Shift+s");
    await expect(page.locator('[data-testid="save-scene-modal"]')).toBeVisible({
      timeout: 15_000,
    });
    await saveViaModal(page, ALPHA);
    await expect.poll(() => registryIds(page), { timeout: 20_000 }).toEqual([ALPHA]);
    await expectDot(page, `scene-tab-${ALPHA}`, false);

    // Beta504 via the new-tab prompt; creation does not switch.
    await page.locator('[data-testid="scene-tab-new-btn"]').click();
    await page.locator('[data-testid="prompt-dialog-input"]').fill(BETA);
    await page.locator('[data-testid="prompt-dialog-confirm-btn"]').click();
    await page.locator(`[data-testid="scene-tab-${BETA}"]`).click();
    await expect(
      page.locator(`[data-testid="scene-tab-${BETA}"]`),
    ).toHaveAttribute("aria-selected", "true", { timeout: 20_000 });

    // Beta: two entities, direct Ctrl+S save (registered) — clean.
    await addEntity(page);
    await addEntity(page);
    await saveViaCtrlS(page, BETA);
    await expectDot(page, `scene-tab-${BETA}`, false);
    await expectDot(page, `scene-tab-${ALPHA}`, false);

    // Beta draft + history in flight: third entity, unsaved.
    await addEntity(page);
    await expectDot(page, `scene-tab-${BETA}`, true);
    expect((await snapshot(page)).entities.length).toBe(3);

    // Move to Alpha at registry level (UI guard would force a
    // Save/Discard resolution; the draft-in-registry is the state
    // under test), edit Alpha, and save IT via Ctrl+S.
    await bridgeSwitch(page, ALPHA);
    expect((await snapshot(page)).name).toBe(ALPHA);
    await addEntity(page);
    expect((await snapshot(page)).entities.length).toBe(2);
    await saveViaCtrlS(page, ALPHA);
    await expectDot(page, `scene-tab-${ALPHA}`, false);

    // The save of Alpha must not have touched Beta: still dirty…
    await expectDot(page, `scene-tab-${BETA}`, true);
    // …its draft intact…
    await bridgeSwitch(page, BETA);
    const betaDraft = await snapshot(page);
    expect(betaDraft.name).toBe(BETA);
    expect(betaDraft.entities.length).toBe(3);
    // …and its Undo history intact (Ctrl+S on Alpha / on Beta did
    // not wipe the log the way load_project did).
    await bridgeUndo(page);
    expect((await snapshot(page)).entities.length).toBe(2);

    // Reopen (OPFS): Alpha persisted with both entities; Beta
    // persisted WITHOUT the never-saved third draft entity.
    await reloadEditor(page, 2);
    await page.locator(`[data-testid="scene-tab-${ALPHA}"]`).click();
    await page.waitForTimeout(1500);
    const alphaReloaded = await snapshot(page);
    expect(alphaReloaded.name).toBe(ALPHA);
    expect(alphaReloaded.entities.length).toBe(2);
    await page.locator(`[data-testid="scene-tab-${BETA}"]`).click();
    await page.waitForTimeout(1500);
    const betaReloaded = await snapshot(page);
    expect(betaReloaded.name).toBe(BETA);
    expect(betaReloaded.entities.length).toBe(2);
  });

  test("edit during the deferred write: receipt says advanced, draft stays dirty, OPFS holds the snapshot", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    page.setDefaultTimeout(30_000);
    await openFreshEditor(page);

    await addEntity(page);
    await page.keyboard.press("Control+Shift+s");
    await expect(page.locator('[data-testid="save-scene-modal"]')).toBeVisible({
      timeout: 15_000,
    });
    await saveViaModal(page, GAMMA);
    await expectDot(page, `scene-tab-${GAMMA}`, false);

    // Start the real write, let its first poll capture the snapshot
    // and park on the OPFS await (microtask yields — wasm-bindgen
    // polls the future off the synchronous path), dispatch an edit
    // inside that window, then read the receipt the write returns.
    const receipt = await page.evaluate(async (duringId) => {
      const w = window as any;
      const pending = w.__editorTest__.save_scene("Gamma504");
      await Promise.resolve();
      await Promise.resolve();
      await Promise.resolve();
      w.__editorTest__.dispatch_command(
        JSON.stringify({
          command: {
            type: "CreateEntity",
            id: duringId,
            name: "DuringSave504",
            components: [
              { type_id: "editor.Name", values: { name: "DuringSave504" } },
            ],
          },
          metadata: { authorship: "test", timestamp: 0 },
        }),
      );
      const raw = await pending;
      return typeof raw === "string" ? JSON.parse(raw) : raw;
    }, DURING_ID);
    expect(receipt.name).toBe(GAMMA);
    expect(receipt.sceneId).toBeTruthy();
    expect(receipt.focusState).toBe("advanced");
    expect(receipt.currentRevision).toBeGreaterThan(receipt.persistedRevision);

    // The in-flight edit is in the draft and still dirty — the
    // landing save did not mark it saved.
    const draft = await snapshot(page);
    expect(draft.entities.map((e) => e.id)).toContain(DURING_ID);
    await expectDot(page, `scene-tab-${GAMMA}`, true);

    // OPFS holds the pre-edit snapshot: after reload the during-save
    // entity is absent (it was never part of the persisted write).
    await reloadEditor(page, 1);
    const persisted = await snapshot(page);
    expect(persisted.name).toBe(GAMMA);
    expect(persisted.entities.map((e) => e.id)).not.toContain(DURING_ID);
    expect(persisted.entities.length).toBe(1);
  });
});
