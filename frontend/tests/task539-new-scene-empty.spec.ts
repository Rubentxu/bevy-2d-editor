/**
 * TASK-539 — a new scene starts EMPTY by default; copying the
 * current scene's contents is an explicit choice in the create
 * dialog, never a silent clone.
 *
 * Characterization of the pre-fix paths (audit /tmp/ux-audit-1
 * shot 45 + code read at HEAD):
 * - Rust `SceneRegistry::create` (`scenes.rs`) already builds an
 *   EMPTY `SceneDocument` (`entities: Vec::new()`); neither it nor
 *   the frontend `handleNewScene` copies content.
 * - The audit's "cloned Entity 1" was the pre-TASK-537 focus steal:
 *   `scene_create` claimed registry `current` for the new scene
 *   while the focus still held the provisional boot document, so
 *   the new tab presented the OLD document (Entity 1) as its own.
 *   TASK-537 stopped the steal (creating no longer activates), so
 *   today's residual defects are: (a) the dialog never names the
 *   empty-vs-copy choice (AC2), and (b) there is no explicit copy
 *   option at all (AC1's "salvo que el usuario elija copiar").
 *
 * Defined behavior (this spec, real WASM + UI):
 *  1. The New Scene dialog offers an unchecked-by-default option
 *     in plain language to start with a copy of the current scene.
 *  2. Creating without that option yields an EMPTY scene
 *     (hierarchy 0, snapshot entities 0) once switched to.
 *  3. Creating WITH that option yields a scene holding a copy of
 *     the current scene's entities.
 *  4. Creating activates the new scene (TASK-573): from a clean
 *     source the switch is immediate; from a dirty source the
 *     activation waits behind the unsaved-changes guard and the
 *     current scene stays put until it resolves. (Rust create
 *     itself still never claims current from a provisional focus
 *     — TASK-537 — the frontend switch is explicit.)
 *
 * Run: ./node_modules/.bin/playwright test \
 *   tests/task539-new-scene-empty.spec.ts \
 *   --config=playwright.task539.config.ts   (port 53139)
 */
import { expect, Page, test } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { dismissOnboardingIfVisible } from "./helpers/canonical-ui";

const WASM_LOAD_TIMEOUT = 120_000;
const EMPTY = "Empty539";
const COPY = "Copy539";

const COPY_CHECKBOX = '[data-testid="prompt-dialog-copy-checkbox"]';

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

/** CHAR539 dump: tabs, current pointer, snapshot identity/entities. */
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
    };
  });
  console.log(`CHAR539 ${label} ${JSON.stringify(data)}`);
}

async function openFreshEditor(page: Page): Promise<void> {
  await page.setViewportSize({ width: 1920, height: 1080 });
  await page.goto("/?skip-welcome=1");
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.waitForTimeout(1000);
  await dismissOnboardingIfVisible(page);
  await expect.poll(async () => tabCount(page), { timeout: 30_000 }).toBe(1);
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

/** Open the create dialog; optionally tick the copy option. */
async function openCreateDialog(
  page: Page,
  name: string,
  copy: boolean,
): Promise<void> {
  await page.locator('[data-testid="scene-tab-new-btn"]').click();
  await expect(page.locator('[data-testid="prompt-dialog"]')).toBeVisible({
    timeout: 15_000,
  });
  // AC2: the choice is named in plain language, and copy is never
  // pre-ticked (no silent copy).
  const checkbox = page.locator(COPY_CHECKBOX);
  await expect(checkbox).toBeVisible({ timeout: 15_000 });
  await expect(checkbox).not.toBeChecked();
  const labelText = (
    await page.locator('[data-testid="prompt-dialog-copy-option"]').innerText()
  ).toLowerCase();
  expect(labelText).toContain("copy");
  expect(labelText).toContain("current scene");
  await page.locator('[data-testid="prompt-dialog-input"]').fill(name);
  if (copy) {
    await checkbox.check();
    await expect(checkbox).toBeChecked();
  }
  await page.locator('[data-testid="prompt-dialog-confirm-btn"]').click();
  await expect(page.locator(`[data-testid="scene-tab-${name}"]`)).toBeVisible({
    timeout: 30_000,
  });
}

test.describe("TASK-539 new scene empty by default (explicit copy option)", () => {
  test("create without copy is empty; create with copy duplicates current contents", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    page.setDefaultTimeout(30_000);
    await openFreshEditor(page);
    await dump(page, "boot");

    // ── 1. Create EMPTY without the copy option: TASK-573 activates
    //        the new tab directly (clean boot source, no guard), so
    //        the empty hierarchy shows with no manual tab change.
    await openCreateDialog(page, EMPTY, false);
    await dump(page, "after-create-empty");
    expect((await snapshot(page)).name).toBe(EMPTY);
    await clickTabDiscardingIfGuarded(page, EMPTY);
    await dump(page, "on-empty");
    expect((await snapshot(page)).name).toBe(EMPTY);
    expect((await snapshot(page)).entities).toHaveLength(0);
    await expectHierarchy(page, 0);

    // Give EMPTY one known entity to copy from.
    await addEntity(page);
    await expectHierarchy(page, 1);
    const sourceEntities = (await snapshot(page)).entities;
    expect(sourceEntities).toHaveLength(1);
    await dump(page, "empty-with-1-entity");

    // ── 2. Create COPY with the explicit option: the TASK-573
    //        activation waits behind the dirty guard (source stays
    //        put), and resolving it (Save) lands on the copy showing
    //        the copied entity (AC1's explicit-choice clause).
    await openCreateDialog(page, COPY, true);
    await dump(page, "after-create-copy");
    expect((await snapshot(page)).name).toBe(EMPTY);
    await expectHierarchy(page, 1);

    // The TASK-573 activation already opened the guard on create
    // (a second tab click would be intercepted by its overlay).
    await expect(page.locator('[data-testid="unsaved-dialog"]')).toBeVisible({
      timeout: 15_000,
    });
    await page.locator('[data-testid="unsaved-save-btn"]').click();
    await expectCurrentScene(page, COPY);
    await dump(page, "on-copy");
    expect((await snapshot(page)).name).toBe(COPY);
    await expectHierarchy(page, 1);
    const copiedEntities = (await snapshot(page)).entities;
    expect(copiedEntities).toHaveLength(1);
    expect(copiedEntities[0]?.name).toBe(sourceEntities[0]?.name);

    // The source scene is untouched by the copy (Copy539 is
    // dirty-never-saved, so the switch asks; Discard reverts it
    // to its own copied baseline and lands on the source).
    await clickTabDiscardingIfGuarded(page, EMPTY);
    await expectHierarchy(page, 1);
    await dump(page, "back-on-source");
  });
});
