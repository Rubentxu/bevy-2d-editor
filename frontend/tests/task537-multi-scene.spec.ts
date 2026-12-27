/**
 * TASK-537 — real multi-scene: both scenes visible, switchable and
 * persisted separately.
 *
 * Characterization of the pre-fix paths (live audit /tmp/ux-audit-1
 * shots 45/88/93 + this spec's CHAR537 dumps at HEAD):
 * - Fresh boot mounts an UNREGISTERED (provisional) document; its
 *   registry current may be claimed by the first `scene_create`, so
 *   after creating a second scene the UI marks the new scene active
 *   while the focus still holds the first scene's document (or the
 *   first scene's tab vanishes / becomes unreachable), edits land in
 *   the wrong document, and save+reload keeps only one scene or
 *   mixes contents.
 * - The Rust OPFS layer already persists N scenes by name
 *   (`scenes/<name>.scene.json` + `project.json: scenes[]`, loaded
 *   by `load_project` — TASK-504 receipt path); the defect is the
 *   provisional→registered transition around creation/switching.
 *
 * Defined behavior (this spec, real WASM + OPFS + UI):
 *  1. Create A from the fresh editor (TASK-573: creation activates
 *     A directly), add 1 entity. Create B: BOTH tabs remain
 *     visible, focus stays on A with its entity because the
 *     activation waits behind the dirty guard. Switch to B through
 *     the guard (Save) — B is empty (independent content), add 2
 *     entities.
 *  2. Assets > Scenes lists both scenes and its rows switch scenes
 *     (through the same dirty guard). Switching back A<->B loses
 *     nothing.
 *  3. Save + page reload: both scenes reappear with their separate
 *     contents (A=1 entity, B=2 entities); project.json lists both.
 *  4. Changing tab with dirty edits still asks (guard dialog) —
 *     no regression of the TASK-493/504 receipt guard.
 *
 * Run: ./node_modules/.bin/playwright test \
 *   tests/task537-multi-scene.spec.ts \
 *   --config=playwright.task537.config.ts   (port 53137)
 */
import { expect, Page, test } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { dismissOnboardingIfVisible } from "./helpers/canonical-ui";

const WASM_LOAD_TIMEOUT = 120_000;
const A = "Alpha537";
const B = "Beta537";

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

/** CHAR537 dump: registry, current pointer, snapshot identity, tabs. */
async function dump(page: Page, label: string): Promise<void> {
  const data = await page.evaluate(async () => {
    const w = window as any;
    const t = w.__editorTest__;
    const snapRaw = t.get_scene_snapshot();
    const snap = typeof snapRaw === "string" ? JSON.parse(snapRaw) : snapRaw;
    let currentId: unknown = null;
    try {
      currentId = t.get_current_scene_id?.() ?? null;
    } catch {
      currentId = "error";
    }
    let projectJson: unknown = null;
    try {
      const root = await navigator.storage.getDirectory();
      const h = await root.getFileHandle("project.json");
      const f = await h.getFile();
      projectJson = (await f.text()).slice(0, 400);
    } catch {
      projectJson = null;
    }
    return {
      registry: t.list_scenes_extended(),
      currentId,
      snapName: snap?.name,
      snapId: snap?.scene_id,
      snapEntities: (snap?.entities ?? []).map((e: any) => e.name ?? e.id),
      tabs: Array.from(
        document.querySelectorAll('[data-testid="scene-tabs"] .scene-tab'),
      ).map((el) => ({
        tid: el.getAttribute("data-testid"),
        text: el.textContent?.trim(),
        sel: el.getAttribute("aria-selected"),
        cls: el.className,
      })),
      crumb: document
        .querySelector('[data-testid="mode-context-bar-target"]')
        ?.textContent?.trim(),
      projectJson,
    };
  });
  console.log(`CHAR537 ${label} ${JSON.stringify(data)}`);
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

test.describe("TASK-537 real multi-scene (create/switch/save/reload)", () => {
  test("two scenes stay visible, switchable and separately persisted", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    page.setDefaultTimeout(30_000);
    await openFreshEditor(page);
    await dump(page, "boot");

    // ── 1. Create A from the fresh (provisional) editor; switch to
    //        it for real (focus document must BE A, not the boot doc).
    await createSceneViaPrompt(page, A);
    await dump(page, "after-create-A");
    await clickTabDiscardingIfGuarded(page, A);
    await dump(page, "after-switch-to-A");
    expect((await snapshot(page)).name).toBe(A);
    await expectHierarchy(page, 0);

    await addEntity(page);
    await expectHierarchy(page, 1);
    expect((await snapshot(page)).entities).toHaveLength(1);
    await dump(page, "A-with-1-entity");

    // ── 2. Create B: both tabs visible, focus/content stay on A.
    await createSceneViaPrompt(page, B);
    await dump(page, "after-create-B");
    await expect(page.locator(`[data-testid="scene-tab-${A}"]`)).toBeVisible();
    await expect(page.locator(`[data-testid="scene-tab-${B}"]`)).toBeVisible();
    expect((await snapshot(page)).name).toBe(A);
    await expectHierarchy(page, 1);

    // Switch to B with A dirty: TASK-573 activation on create must
    // ask through the same guard (AC3) — it is already open behind
    // the create (no second tab click; the overlay would intercept
    // it). Save runs the TASK-504 receipt path, then the switch
    // lands on empty B.
    await expect(page.locator('[data-testid="unsaved-dialog"]')).toBeVisible({
      timeout: 15_000,
    });
    await page.locator('[data-testid="unsaved-save-btn"]').click();
    await expectCurrentScene(page, B);
    await dump(page, "after-switch-to-B");
    expect((await snapshot(page)).name).toBe(B);
    await expectHierarchy(page, 0);

    await addEntity(page);
    await addEntity(page);
    await expectHierarchy(page, 2);
    await dump(page, "B-with-2-entities");

    // ── 3. Assets > Scenes lists both and switches (same guard).
    await page
      .locator('[data-testid="asset-navigator-section-scenes"]')
      .click();
    const items = page.getByTestId("asset-navigator-items-scenes");
    await expect(items).toBeVisible({ timeout: 15_000 });
    const listed = await items.locator("li").allTextContents();
    expect(listed.join(" ")).toContain(A);
    expect(listed.join(" ")).toContain(B);
    await page.locator(`[data-testid="asset-scene-row-${A}"]`).click();
    await expect(page.locator('[data-testid="unsaved-dialog"]')).toBeVisible({
      timeout: 15_000,
    });
    await page.locator('[data-testid="unsaved-save-btn"]').click();
    await expectCurrentScene(page, A);
    await expectHierarchy(page, 1);
    await dump(page, "back-on-A-via-assets");

    // Back to B by tab (A clean now): B's 2 entities intact.
    await page.locator(`[data-testid="scene-tab-${B}"]`).click();
    await expectCurrentScene(page, B);
    await expectHierarchy(page, 2);

    // Save B directly (registered), then reload: both persist.
    await page.keyboard.press("Control+s");
    await expect(page.locator('[data-testid="toast-success"]')).toContainText(
      `Saved scene "${B}"`,
      { timeout: 20_000 },
    );
    await dump(page, "before-reload");

    // ── 4. Reload: both scenes back, contents separate.
    await reloadEditor(page, 2);
    await dump(page, "after-reload");
    await page.locator(`[data-testid="scene-tab-${A}"]`).click();
    await expectCurrentScene(page, A);
    await expectHierarchy(page, 1);
    await page.locator(`[data-testid="scene-tab-${B}"]`).click();
    await expectCurrentScene(page, B);
    await expectHierarchy(page, 2);
    await dump(page, "after-reload-tour");
  });
});
