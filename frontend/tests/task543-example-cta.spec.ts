/**
 * TASK-543 — example CTA on the welcome screen and the empty scene.
 *
 * Characterization of the pre-fix first run (UX audit /tmp/ux-audit-1
 * shots 00/09/49): first use landed on an empty Default Scene
 * ("No entities yet") with no guidance, the welcome/tour copy spoke
 * of importing, building, exporting and playing but never of opening
 * an example, and the bundled examples (which load complete and
 * navigable) were hidden in the File menu.
 *
 * Defined behavior (this spec, real WASM + OPFS + GUI clicks):
 *  1. WelcomeOverlay offers "Open Demo-Plataformas example" in one
 *     click; the example loads complete and navigable (5 hierarchy
 *     rows, a row click selects into the Inspector).
 *  2. The empty Hierarchy offers the same action. On a dirty empty
 *     scene the click does NOT bypass the TASK-538 guard: the
 *     unsaved-changes dialog appears, Cancel keeps the document,
 *     Discard then opens the example.
 *  3. The tour mentions the bundled-example routes (step 2 caption,
 *     still 5 steps), and Skip on the welcome still persists the
 *     dismissal across a reload (TASK-360 semantics unchanged).
 *
 * Both CTAs are wired to the one guarded `handleOpenSample` with the
 * shared `FEATURED_SAMPLE_ID`; no loader is invoked directly here.
 *
 * Run: ./node_modules/.bin/playwright test \
 *   tests/task543-example-cta.spec.ts \
 *   --config=playwright.task543.config.ts   (port 53186)
 */
import { expect, Page, test } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { clearWelcomeDismissed } from "./helpers/welcome-state";
import { dismissOnboardingIfVisible } from "./helpers/canonical-ui";

const WASM_LOAD_TIMEOUT = 120_000;
const SCENE = "Empty543";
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

/**
 * First-visit boot (ux-welcome.spec.ts pattern): warm up under
 * `?skip-welcome=1`, clear the dismissal flags, then navigate to `/`
 * WITHOUT the query param (a reload would preserve it and the
 * overlay would never render).
 */
async function openFirstVisit(page: Page): Promise<void> {
  await page.setViewportSize({ width: 1600, height: 1000 });
  await page.goto("/?skip-welcome=1");
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await clearWelcomeDismissed(page);
  await page.goto("/");
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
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

test.describe("TASK-543 example CTA (welcome + empty hierarchy)", () => {
  test("welcome → Open example → example loaded and navigable", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    page.setDefaultTimeout(30_000);
    await openFirstVisit(page);

    const overlay = page.locator('[data-testid="welcome-overlay"]');
    await expect(overlay).toBeVisible({ timeout: LOAD_TIMEOUT });
    const cta = page.locator('[data-testid="welcome-open-example-btn"]');
    await expect(cta).toBeVisible({ timeout: LOAD_TIMEOUT });
    await expect(cta).toContainText("Demo-Plataformas");

    await cta.click();
    await expect(overlay).toBeHidden({ timeout: 20_000 });
    await expectDemoSceneLoaded(page);

    const snap = await snapshot(page);
    expect(snap.name).toBe("DemoPlataformas");
    expect(snap.entities).toHaveLength(DEMO_ENTITY_NAMES.length);

    // Navigable: selecting a row lands in the Inspector.
    const panel = page.locator('[data-testid="hierarchy-panel"]');
    await panel
      .locator('[data-testid^="hierarchy-entity-"]', { hasText: "Player" })
      .first()
      .click();
    await expect(
      page.locator('[data-testid="inspector-panel"]'),
    ).not.toContainText("No entity selected", { timeout: 20_000 });
  });

  test("empty hierarchy → Open example goes through the TASK-538 dirty guard", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    page.setDefaultTimeout(30_000);
    await openFreshEditor(page);
    await createSceneViaPrompt(page, SCENE);
    await clickTabDiscardingIfGuarded(page, SCENE);
    expect((await snapshot(page)).name).toBe(SCENE);
    await expectHierarchy(page, 0);

    const emptyCta = page.locator('[data-testid="hierarchy-empty-cta"]');
    await expect(emptyCta).toBeVisible({ timeout: LOAD_TIMEOUT });
    await expect(emptyCta).toContainText("No entities yet");
    const exampleBtn = page.locator(
      '[data-testid="hierarchy-empty-open-example-btn"]',
    );
    await expect(exampleBtn).toBeVisible({ timeout: LOAD_TIMEOUT });
    await expect(exampleBtn).toContainText("Demo-Plataformas");

    // A freshly created + switched scene is stamped dirty
    // (TASK-538 probe: logState {dirty:true, size:0}), so this empty
    // state is a guarded one — the CTA must ask, never bypass.
    await expect(activeDirtyDot(page)).toBeVisible({ timeout: 20_000 });

    await exampleBtn.click();
    const dialog = page.locator('[data-testid="unsaved-dialog"]');
    await expect(dialog).toBeVisible({ timeout: 15_000 });
    await expect(dialog).toContainText(SCENE);

    // Cancel keeps the (empty, dirty) document untouched.
    await page.locator('[data-testid="unsaved-cancel-btn"]').click();
    await expect(dialog).toBeHidden({ timeout: 15_000 });
    await expectHierarchy(page, 0);
    await expect(activeDirtyDot(page)).toBeVisible({ timeout: 20_000 });
    expect((await snapshot(page)).name).toBe(SCENE);

    // Discard opens the example through the same guarded route.
    await exampleBtn.click();
    await expect(dialog).toBeVisible({ timeout: 15_000 });
    await page.locator('[data-testid="unsaved-discard-btn"]').click();
    await expectDemoSceneLoaded(page);
    await expect(page.locator('[data-testid="unsaved-dialog"]')).toHaveCount(0);
  });

  test("tour mentions the example routes; welcome Skip still persists", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    page.setDefaultTimeout(30_000);
    await openFirstVisit(page);

    const overlay = page.locator('[data-testid="welcome-overlay"]');
    await expect(overlay).toBeVisible({ timeout: LOAD_TIMEOUT });

    // Tour: step 2 caption names the bundled-example routes; the
    // walkthrough keeps its 5-step shape.
    await page.locator('[data-testid="welcome-tour-btn"]').click();
    await expect(page.locator('[data-testid="tour-stepper"]')).toBeVisible({
      timeout: LOAD_TIMEOUT,
    });
    await expect(
      page.locator('[data-testid="tour-step-counter"]'),
    ).toContainText("Step 1 of 5: Import & Assign PNG");
    await page.locator('[data-testid="tour-next-btn"]').click();
    await expect(
      page.locator('[data-testid="tour-step-counter"]'),
    ).toContainText("Step 2 of 5: Build Levels");
    const caption = page.locator('[data-testid="tour-step-caption"]');
    await expect(caption).toContainText("bundled example");
    await expect(caption).toContainText("empty Hierarchy");
    await page.locator('[data-testid="tour-skip-btn"]').click();
    await expect(page.locator('[data-testid="tour-stepper"]')).toBeHidden({
      timeout: LOAD_TIMEOUT,
    });

    // Taking/skipping the tour does not persist the dismissal: a
    // fresh navigation shows the welcome once more (TASK-360).
    await page.goto("/");
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    await expect(overlay).toBeVisible({ timeout: LOAD_TIMEOUT });

    // Skip persists for good across a reload.
    await page.locator('[data-testid="welcome-skip-btn"]').click();
    await expect(overlay).toBeHidden({ timeout: LOAD_TIMEOUT });
    await page.goto("/");
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    await expect(page.locator('[data-testid="welcome-overlay"]')).toHaveCount(
      0,
    );
    await page.waitForTimeout(1500);
    await expect(page.locator('[data-testid="welcome-overlay"]')).toHaveCount(
      0,
    );
  });
});
