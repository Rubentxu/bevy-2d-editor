/**
 * TASK-493 (R11-D) — first save confirmed by REGISTERED identity.
 *
 * Characterization at HEAD (pre-fix, code-read + pure matrix in
 * scene-list-reconciliation.test.ts): useScenes reconciled the
 * open document into the registry BY NAME (`find(s => s.name ===
 * identity.name)`), `refresh()` returned before its trailing read
 * landed, the Ctrl+S fallback direct-saved on a snapshot-name
 * match, and guard save-and-switch saved provisional scenes
 * silently under the working title. A pre-first-save document
 * sharing a title with a registered scene could therefore be
 * adopted by that scene's identity, and a first save could claim
 * success before the registered identity was observed.
 *
 * Defined behavior (this spec, real WASM + UI):
 *  1. Same-title twin document (loaded via the test bridge, the
 *     only UI-reachable unregistered-doc state beside a same-name
 *     registered scene): Ctrl+S opens the naming modal instead of
 *     direct-saving over the registered scene; Cancel preserves
 *     twin, tab and dirty; confirming under a new name registers
 *     exactly that id and leaves the original scene file intact.
 *  2. Provisional current beside registered scenes: guard
 *     Save-and-Switch routes through the same naming modal
 *     (Cancel → intent dropped, still editing, nothing
 *     registered); confirm → registered identity observed clean
 *     → switch executes; the saved document survives
 *     switch-away-and-back unchanged.
 *
 * Reuses TASK-488's identity spec patterns (fresh editor, tab/dot
 * helpers, registry reads); no E2E duplication beyond this focal.
 */
import { expect, Page, test } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { dismissOnboardingIfVisible } from "./helpers/canonical-ui";

const WASM_LOAD_TIMEOUT = 120_000;
const DUP = "Dup493";
const DUP_TWIN = "Dup493Twin";
const ALPHA = "Alpha493";
const BETA = "Beta493";
const TWIN_SCENE = "Twin493Scene";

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

async function sortedRegistryIds(page: Page): Promise<string[]> {
  return (await registryIds(page)).slice().sort();
}

async function snapshot(page: Page): Promise<{
  name: string;
  scene_id: string;
  entities: unknown[];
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

async function saveViaModal(page: Page, name: string): Promise<void> {
  await page.locator('[data-testid="save-scene-name-input"]').fill(name);
  await page.locator('[data-testid="save-scene-confirm-btn"]').click();
  await expect(page.locator('[data-testid="toast-success"]')).toContainText(
    `Saved scene "${name}"`,
    { timeout: 20_000 },
  );
}

/** Load an unregistered document through the exposed test bridge. */
async function loadTwinDoc(
  page: Page,
  sceneId: string,
  name: string,
): Promise<void> {
  await page.evaluate(
    ([sid, nm]) => {
      const w = window as any;
      w.__editorTest__.load_scene_json(
        JSON.stringify({ version: "0.1", scene_id: sid, name: nm, entities: [] }),
      );
    },
    [sceneId, name] as const,
  );
  await page.waitForTimeout(1500);
}

test.describe("TASK-493 first save by registered identity (R11-D)", () => {
  test("same-title twin: Ctrl+S routes to naming modal (no overwrite of the registered scene); confirm registers the new id", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    page.setDefaultTimeout(30_000);
    await openFreshEditor(page);
    expect(await registryIds(page)).toEqual([]);

    // Register the original scene carrying two entities.
    await addEntity(page);
    await addEntity(page);
    const original = await snapshot(page);
    expect(original.entities.length).toBe(2);
    await page.keyboard.press("Control+Shift+s");
    await expect(page.locator('[data-testid="save-scene-modal"]')).toBeVisible({
      timeout: 15_000,
    });
    await saveViaModal(page, DUP);
    await expect.poll(() => registryIds(page), { timeout: 20_000 }).toEqual([DUP]);
    await expectDot(page, `scene-tab-${DUP}`, false);

    // Twin: unregistered doc with the SAME title as registered DUP.
    await loadTwinDoc(page, "twin-493", DUP);
    await addEntity(page);
    const twin = await snapshot(page);
    expect(twin.scene_id).toBe("twin-493");
    expect(twin.name).toBe(DUP);
    expect(twin.entities.length).toBe(1);

    // Ctrl+S must open the naming modal — never direct-save the
    // twin over the registered DUP scene file.
    await page.keyboard.press("Control+s");
    await expect(page.locator('[data-testid="save-scene-modal"]')).toBeVisible({
      timeout: 15_000,
    });
    expect(await sortedRegistryIds(page)).toEqual([DUP]);

    // Cancel: twin document, tab and dirty state preserved.
    await page.locator('[data-testid="save-scene-cancel-btn"]').click();
    await expect(page.locator('[data-testid="save-scene-modal"]')).toHaveCount(0);
    expect((await snapshot(page)).scene_id).toBe("twin-493");
    expect(await sortedRegistryIds(page)).toEqual([DUP]);

    // Confirm under a new name: registers exactly that identity.
    await page.keyboard.press("Control+s");
    await expect(page.locator('[data-testid="save-scene-modal"]')).toBeVisible({
      timeout: 15_000,
    });
    await saveViaModal(page, DUP_TWIN);
    await expect
      .poll(() => sortedRegistryIds(page), { timeout: 20_000 })
      .toEqual([DUP, DUP_TWIN].sort());
    await expectDot(page, `scene-tab-${DUP_TWIN}`, false);

    // The original registered scene was not overwritten: switching
    // back reopens its two-entity document, not the twin's one.
    await page.locator(`[data-testid="scene-tab-${DUP}"]`).click();
    await page.waitForTimeout(1500);
    const reopened = await snapshot(page);
    expect(reopened.name).toBe(DUP);
    expect(reopened.entities.length).toBe(2);
  });

  test("provisional guard Save-and-Switch: naming modal with Cancel; confirm registers then switches; document survives reopen", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    page.setDefaultTimeout(30_000);
    await openFreshEditor(page);

    // Alpha493 registered from the provisional doc, then Beta493.
    await addEntity(page);
    await page.keyboard.press("Control+Shift+s");
    await expect(page.locator('[data-testid="save-scene-modal"]')).toBeVisible({
      timeout: 15_000,
    });
    await saveViaModal(page, ALPHA);
    await expect.poll(() => registryIds(page), { timeout: 20_000 }).toEqual([ALPHA]);

    await page.locator('[data-testid="scene-tab-new-btn"]').click();
    await page.locator('[data-testid="prompt-dialog-input"]').fill(BETA);
    await page.locator('[data-testid="prompt-dialog-confirm-btn"]').click();
    await expect
      .poll(() => sortedRegistryIds(page), { timeout: 20_000 })
      .toEqual([ALPHA, BETA].sort());
    // Creation never switches away from the current scene
    // (handleNewScene design); activate Beta explicitly.
    await page.locator(`[data-testid="scene-tab-${BETA}"]`).click();
    await expect(
      page.locator(`[data-testid="scene-tab-${BETA}"]`),
    ).toHaveAttribute("aria-selected", "true", { timeout: 20_000 });

    // Provisional twin (no registered entry) becomes current.
    await loadTwinDoc(page, "twin2-493", "FreshTwin493");
    await addEntity(page);
    expect((await snapshot(page)).scene_id).toBe("twin2-493");
    await expect.poll(async () => tabCount(page), { timeout: 15_000 }).toBe(3);

    // Switch attempt to Alpha493 → dirty guard → Save.
    await page.locator(`[data-testid="scene-tab-${ALPHA}"]`).click();
    await expect(page.locator('[data-testid="unsaved-dialog"]')).toBeVisible({
      timeout: 15_000,
    });
    await page.locator('[data-testid="unsaved-save-btn"]').click();

    // Same first-name policy as Ctrl+S: naming modal, no silent
    // save under the working title.
    await expect(page.locator('[data-testid="save-scene-modal"]')).toBeVisible({
      timeout: 15_000,
    });
    expect(await sortedRegistryIds(page)).toEqual([ALPHA, BETA].sort());

    // Cancel: intent dropped, back to editing the twin; registry
    // untouched and no switch happened.
    await page.locator('[data-testid="save-scene-cancel-btn"]').click();
    await expect(page.locator('[data-testid="save-scene-modal"]')).toHaveCount(0);
    await expect(page.locator('[data-testid="unsaved-dialog"]')).toHaveCount(0);
    expect((await snapshot(page)).scene_id).toBe("twin2-493");
    expect(await sortedRegistryIds(page)).toEqual([ALPHA, BETA].sort());
    await expect(
      page.locator('[data-testid="scene-tabs"] .scene-tab.active'),
    ).toContainText("FreshTwin493");

    // Re-trigger the switch and confirm: registered identity
    // observed, then the deferred switch to Alpha493 executes.
    await page.locator(`[data-testid="scene-tab-${ALPHA}"]`).click();
    await expect(page.locator('[data-testid="unsaved-dialog"]')).toBeVisible({
      timeout: 15_000,
    });
    await page.locator('[data-testid="unsaved-save-btn"]').click();
    await expect(page.locator('[data-testid="save-scene-modal"]')).toBeVisible({
      timeout: 15_000,
    });
    await saveViaModal(page, TWIN_SCENE);
    await expect
      .poll(() => sortedRegistryIds(page), { timeout: 20_000 })
      .toEqual([ALPHA, BETA, TWIN_SCENE].sort());
    await expect(
      page.locator(`[data-testid="scene-tab-${ALPHA}"]`),
    ).toHaveAttribute("aria-selected", "true", { timeout: 20_000 });
    await expectDot(page, `scene-tab-${TWIN_SCENE}`, false);
    await expect(page.locator('[data-testid="unsaved-dialog"]')).toHaveCount(0);

    // Reopen the saved twin scene: its document is intact.
    await page.locator(`[data-testid="scene-tab-${TWIN_SCENE}"]`).click();
    await page.waitForTimeout(1500);
    const reopened = await snapshot(page);
    expect(reopened.name).toBe(TWIN_SCENE);
    expect(reopened.entities.length).toBe(1);
    await expectDot(page, `scene-tab-${TWIN_SCENE}`, false);
  });
});
