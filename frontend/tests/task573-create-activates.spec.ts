/**
 * TASK-573 — creating a scene from its dialog activates the new
 * tab (LUMI-1 / TASK-557 step 2: the scene was registered but the
 * user kept editing Default Scene and had to find the new tab).
 *
 * Characterization of the pre-fix path (code read at HEAD):
 * `handleNewScene` only called `scene_create`/`scene_create_copy`
 * and refreshed the list — no switch ever followed. Rust
 * `scene_create` deliberately does not claim registry current
 * when a provisional document is focused (TASK-537), and with a
 * registered current it only claims current when none exists, so
 * the new scene could never become active on its own.
 *
 * Defined behavior (this spec, real WASM + UI):
 *  1. Create from the dialog (clean source) activates the new
 *     tab immediately: it is editable with no manual tab change,
 *     and the dialog names the activation in plain language (AC1).
 *  2. Cancelling the create dialog leaves the active tab and the
 *     tab list untouched (AC2).
 *  3. With a dirty current scene, activation waits behind the
 *     same unsaved-changes guard as a tab click (TASK-538/493):
 *     the guard opens first, Cancel keeps editing the dirty
 *     scene (new tab registered but inactive), and only a
 *     Save/Discard resolution lands on the new scene.
 *
 * Run: ./node_modules/.bin/playwright test \
 *   tests/task573-create-activates.spec.ts \
 *   --config=playwright.task573.config.ts   (port 53173)
 */
import { expect, Page, test } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { dismissOnboardingIfVisible } from "./helpers/canonical-ui";

const WASM_LOAD_TIMEOUT = 120_000;
const ACTIVE = "Active573";
const GUARDED = "Guarded573";
const CANCELLED = "Cancelled573";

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

/** CHAR573 dump: tabs with aria-selected, snapshot identity/entities. */
async function dump(page: Page, label: string): Promise<void> {
  const data = await page.evaluate(async () => {
    const w = window as any;
    const t = w.__editorTest__;
    const snapRaw = t.get_scene_snapshot();
    const snap = typeof snapRaw === "string" ? JSON.parse(snapRaw) : snapRaw;
    return {
      registry: t.list_scenes_extended(),
      snapName: snap?.name,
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
    };
  });
  console.log(`CHAR573 ${label} ${JSON.stringify(data)}`);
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
  await expect(page.locator(`[data-testid="scene-tab-${name}"]`)).toHaveAttribute(
    "aria-selected",
    "true",
    { timeout: 20_000 },
  );
}

async function addEntity(page: Page): Promise<void> {
  await page.locator('[data-testid="add-entity-btn"]').first().click();
  await page.waitForTimeout(1200);
}

/** Open the create dialog; the activation must be named (AC1). */
async function openCreateDialog(page: Page): Promise<void> {
  await page.locator('[data-testid="scene-tab-new-btn"]').click();
  await expect(page.locator('[data-testid="prompt-dialog"]')).toBeVisible({
    timeout: 15_000,
  });
  const description = (
    await page.locator('[data-testid="prompt-dialog-description"]').innerText()
  ).toLowerCase();
  expect(description).toContain("active tab");
  // TASK-539 regression: copy stays an explicit unchecked option.
  await expect(
    page.locator('[data-testid="prompt-dialog-copy-checkbox"]'),
  ).not.toBeChecked();
}

test.describe("TASK-573 create from dialog activates the new tab", () => {
  test("clean create activates and is editable; cancel preserves; dirty create waits behind the guard", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    page.setDefaultTimeout(30_000);
    await openFreshEditor(page);
    await dump(page, "boot");
    const bootName = (await snapshot(page)).name;

    // ── AC2 first (clean boot source): cancelling the create
    //        dialog changes neither the active tab nor the list.
    await openCreateDialog(page);
    await page.locator('[data-testid="prompt-dialog-input"]').fill(CANCELLED);
    await page.locator('[data-testid="prompt-dialog-cancel-btn"]').click();
    await expect(page.locator('[data-testid="prompt-dialog"]')).toHaveCount(0);
    expect(await tabCount(page)).toBe(1);
    expect((await snapshot(page)).name).toBe(bootName);
    await dump(page, "after-cancel");

    // ── AC1/AC3: clean create activates directly; the new scene
    //        is editable with no manual tab change.
    await openCreateDialog(page);
    await page.locator('[data-testid="prompt-dialog-input"]').fill(ACTIVE);
    await page.locator('[data-testid="prompt-dialog-confirm-btn"]').click();
    await expectCurrentScene(page, ACTIVE);
    await dump(page, "after-create-active");
    expect((await snapshot(page)).name).toBe(ACTIVE);
    expect((await snapshot(page)).entities).toHaveLength(0);
    await expectHierarchy(page, 0);

    await addEntity(page);
    await expectHierarchy(page, 1);
    await dump(page, "active-with-1-entity");

    // ── Dirty source: creating another scene must NOT bypass the
    //        unsaved-changes guard. The guard opens first and the
    //        dirty scene stays active until it resolves.
    await openCreateDialog(page);
    await page.locator('[data-testid="prompt-dialog-input"]').fill(GUARDED);
    await page.locator('[data-testid="prompt-dialog-confirm-btn"]').click();
    await expect(page.locator('[data-testid="unsaved-dialog"]')).toBeVisible({
      timeout: 15_000,
    });
    await expect(page.locator(`[data-testid="scene-tab-${GUARDED}"]`)).toBeVisible({
      timeout: 15_000,
    });
    // Still editing the dirty source behind the guard.
    expect((await snapshot(page)).name).toBe(ACTIVE);
    await expect(page.locator(`[data-testid="scene-tab-${ACTIVE}"]`)).toHaveClass(
      /active/,
    );
    await expectHierarchy(page, 1);
    await dump(page, "guard-open");

    // Guard Cancel: keep editing the dirty scene; the new tab is
    // registered but stays inactive.
    await page.locator('[data-testid="unsaved-cancel-btn"]').click();
    await expect(page.locator('[data-testid="unsaved-dialog"]')).toHaveCount(0);
    expect((await snapshot(page)).name).toBe(ACTIVE);
    await expectCurrentScene(page, ACTIVE);
    await dump(page, "after-guard-cancel");

    // Re-trigger via the tab: Discard resolution lands on the new
    // (empty) scene.
    await page.locator(`[data-testid="scene-tab-${GUARDED}"]`).click();
    await expect(page.locator('[data-testid="unsaved-dialog"]')).toBeVisible({
      timeout: 15_000,
    });
    await page.locator('[data-testid="unsaved-discard-btn"]').click();
    await expectCurrentScene(page, GUARDED);
    await dump(page, "on-guarded");
    expect((await snapshot(page)).name).toBe(GUARDED);
    expect((await snapshot(page)).entities).toHaveLength(0);
    await expectHierarchy(page, 0);
  });
});
