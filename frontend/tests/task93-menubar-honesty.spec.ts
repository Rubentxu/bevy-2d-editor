import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task93-menubar-honesty (TASK-93) — the MenuBar brand must not present
 * another scene's name as the project, and there must be exactly one
 * Play/Stop control in the DOM.
 *
 * Walkthrough cycle 3 (A2/F2, A3/F8): the brand derived
 * `scenes[0]?.name` as project name, so with "Default Scene" open it
 * showed "AlphaScene" (the first scene) while the StatusBar correctly
 * showed the open scene. The gateway exposes no project name
 * (project_exists/load_project only; ProjectMetadata.name never
 * crosses to JS) — same fabrication removed from StatusBar in
 * TASK-88. Separately, a legacy inert copy of the toolbar Run group
 * duplicated play-btn/stop-btn in the DOM (count=2), breaking testid
 * uniqueness even though only the menubar-actions button is visible.
 *
 * The third Play surface (ModeContextBar, formerly testids
 * mode-context-bar-play-btn/stop-btn) duplicated this menubar Play;
 * TASK-553 removed it, leaving this button the single primary Play.
 *
 * Config: playwright.task93.config.ts (port 5279, 1280x800).
 */

const WASM_LOAD_TIMEOUT = 120_000;
const FIRST_SCENE = "AlphaScene";
const OPEN_SCENE = "Task93Beta";

async function boot(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.waitForFunction(
    () =>
      typeof (window as any).__editorTest__.scene_create === "function" &&
      typeof (window as any).__editorTest__.scene_switch === "function" &&
      typeof (window as any).__editorTest__.list_scenes_extended === "function" &&
      typeof (window as any).__editorTest__.get_current_scene_id === "function",
    undefined,
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.waitForTimeout(1000);
}

interface SceneRow {
  id: string;
  name: string;
  is_active: boolean;
}

/**
 * Setup only (bridge): bootstrap the project, create AlphaScene and
 * Task93Beta, then open whichever of the two is NOT scenes[0] so the
 * open scene differs from the first scene (the walkthrough setup).
 * Returns the scene names the brand must never present.
 */
async function seedTwoScenesOpenSecond(
  page: Page,
): Promise<{ firstName: string; openName: string }> {
  await page.evaluate(async () => {
    const w = window as any;
    try {
      await (w as any).__editorTest__.load_project();
    } catch {
      (w as any).__editorTest__.load_scene_json(
        JSON.stringify({
          version: "0.1",
          scene_id: "default",
          name: "Default Scene",
          entities: [],
        }),
      );
      await (w as any).__editorTest__.save_scene("default");
      await (w as any).__editorTest__.load_project();
    }
  });

  await page.evaluate(
    async (names) => {
      const w = window as any;
      for (const name of names) {
        if (!(w as any).__editorTest__.list_scenes_extended().some((s: any) => s.name === name)) {
          await (w as any).__editorTest__.scene_create(name);
        }
      }
    },
    [FIRST_SCENE, OPEN_SCENE],
  );

  const plan = await page.evaluate(() => {
    const w = window as any;
    const scenes = (w as any).__editorTest__.list_scenes_extended();
    const first = scenes[0];
    const wanted = scenes.filter(
      (s: any) => s.name === "AlphaScene" || s.name === "Task93Beta",
    );
    const target = wanted.find((s: any) => s.id !== first.id) ?? wanted[0];
    return {
      firstName: first.name as string,
      targetId: target.id as string,
      targetName: target.name as string,
    };
  });
  expect(plan.targetId).toBeTruthy();
  expect(plan.firstName).not.toBe(plan.targetName);

  await page.evaluate(async (id) => {
    const w = window as any;
    const res = await (w as any).__editorTest__.scene_switch(id);
    const parsed = typeof res === "string" ? JSON.parse(res) : res;
    if (parsed?.dirtyPromptRequired) {
      await (w as any).__editorTest__.scene_switch_commit(id);
    }
  }, plan.targetId);

  // list_scenes_extended/get_current_scene_id are synchronous bridge
  // exports; the predicate must stay sync (an async fn returns a
  // truthy Promise and waitForFunction would pass immediately).
  await page.waitForFunction(
    (expectedId) => (window as any).__editorTest__.get_current_scene_id() === expectedId,
    plan.targetId,
    { timeout: 15_000 },
  );

  const check = await page.evaluate(() => {
    const w = window as any;
    const scenes = (w as any).__editorTest__.list_scenes_extended() as SceneRow[];
    return {
      firstName: scenes[0].name,
      openName: scenes.find((s) => s.is_active)?.name ?? "",
    };
  });
  expect(check.firstName).toBe(plan.firstName);
  expect(check.openName).toBe(plan.targetName);
  return { firstName: check.firstName, openName: check.openName };
}

test.describe("TASK-93 MenuBar honesty", () => {
  test.beforeEach(async ({ page }) => {
    await boot(page);
  });

  test("brand does not present scenes[0] as the project while another scene is open", async ({
    page,
  }) => {
    const { firstName, openName } = await seedTwoScenesOpenSecond(page);

    // Setup truth: the StatusBar Scene segment names the open scene.
    await expect(
      page.locator('[data-testid="status-segment-scene"]'),
    ).toContainText(openName, { timeout: 10_000 });

    // AC1: the brand must not show the first scene's name as project
    // (nor the open scene duplicated as a fake project name).
    const brand = page.locator(".menubar-brand");
    await expect(brand).toBeVisible();
    await expect(brand).not.toContainText(firstName);
    await expect(brand).not.toContainText(openName);
    await expect(brand).not.toContainText(FIRST_SCENE);
    await expect(brand).not.toContainText(OPEN_SCENE);
    await expect(brand).not.toContainText("Untitled");
  });

  test("exactly one play-btn/stop-btn in the DOM and it toggles Play/Stop by click", async ({
    page,
  }) => {
    // AC2: unique testid in the DOM (not just :visible) — the legacy
    // inert copy inside .menubar-legacy-actions must be gone.
    await expect(page.locator('[data-testid="play-btn"]')).toHaveCount(1);
    await expect(page.locator('[data-testid="stop-btn"]')).toHaveCount(0);

    const playBtn = page.locator('[data-testid="play-btn"]');
    await expect(playBtn).toBeVisible();
    await playBtn.focus();
    await expect(playBtn).toBeFocused();

    await playBtn.click();
    await expect(page.locator('[data-testid="stop-btn"]')).toHaveCount(1);
    await expect(page.locator('[data-testid="play-btn"]')).toHaveCount(0);
    await expect(page.locator('[data-testid="stop-btn"]')).toBeVisible();

    await page.locator('[data-testid="stop-btn"]').click();
    await expect(page.locator('[data-testid="play-btn"]')).toHaveCount(1);
    await expect(page.locator('[data-testid="stop-btn"]')).toHaveCount(0);
    await expect(page.locator('[data-testid="play-btn"]')).toBeVisible();
  });
});
