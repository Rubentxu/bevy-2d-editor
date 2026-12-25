import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

async function activeTestId(page: Page): Promise<string | null> {
  return page.evaluate(
    () => document.activeElement?.getAttribute("data-testid") ?? null,
  );
}

async function expectActive(page: Page, testId: string): Promise<void> {
  await expect.poll(() => activeTestId(page)).toBe(testId);
}

const WASM_LOAD_TIMEOUT = 120_000;

test.describe("Multi-Scene", { tag: ["@persistence"] }, () => {
  test.beforeEach(async ({ page }) => {
    await page.goto("/?skip-welcome=1");
    await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
      timeout: WASM_LOAD_TIMEOUT,
    });
    await waitForEditorReady(page);

    await page.waitForFunction(
      () =>
        typeof (window as any).__editorTest__.scene_create === "function" &&
        typeof (window as any).__editorTest__.scene_switch === "function" &&
        typeof (window as any).__editorTest__.scene_delete === "function" &&
        typeof (window as any).__editorTest__.list_scenes_extended === "function",
      { timeout: WASM_LOAD_TIMEOUT },
    );

    // Bootstrap project.json: in a fresh OPFS the project file does not
    // exist yet, so load_project() would fail with "project.json not found".
    // Saving the default scene creates it (update_project_metadata).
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

    // Ensure clean state: delete all scenes except the default, then recreate
    const scenes = await page.evaluate(() =>
      (window as any).__editorTest__.list_scenes_extended(),
    );
    for (const s of scenes) {
      if (scenes.length === 1) break;
      await page.evaluate(
        (id: string) => (window as any).__editorTest__.scene_delete(id),
        s.id,
      );
    }
  });

  test("create new scene via + button, verify appears in tabs", async ({
    page,
  }) => {
    // Load a fresh project first
    await page.evaluate(() => (window as any).__editorTest__.load_project());

    const initialScenes = await page.evaluate(() =>
      (window as any).__editorTest__.list_scenes_extended(),
    );
    const initialCount = initialScenes.length;

    // Click the + button — opens the in-app PromptDialog (window.prompt
    // was replaced by a custom dialog, T3.2).
    await page.locator('[data-testid="scene-tab-new-btn"]').click();
    const promptInput = page.locator('[data-testid="prompt-dialog-input"]');
    await expect(promptInput).toBeVisible({ timeout: 10_000 });
    await expectActive(page, "prompt-dialog-input");
    await promptInput.fill("Test Scene");
    await expect(promptInput).toHaveValue("Test Scene");
    await page.locator('[data-testid="prompt-dialog-confirm-btn"]').click();

    // Wait for the new scene to appear
    await page.waitForFunction(
      (prev) => (window as any).__editorTest__.list_scenes_extended().length === prev + 1,
      initialCount,
      { timeout: 5000 },
    );

    const scenes = await page.evaluate(() =>
      (window as any).__editorTest__.list_scenes_extended(),
    );
    expect(scenes).toHaveLength(initialCount + 1);
    const newScene = scenes.find((s: any) => s.name === "Test Scene");
    expect(newScene).toBeDefined();
  });

  test("switch scene, verify current scene changes", async ({ page }) => {
    await page.evaluate(() => (window as any).__editorTest__.load_project());

    // Create a second scene
    const newId = await page.evaluate(() =>
      (window as any).__editorTest__.scene_create("Scene B"),
    );
    const scenesBefore = await page.evaluate(() =>
      (window as any).__editorTest__.list_scenes_extended(),
    );
    const initialId = scenesBefore.find((s: any) => s.is_active).id;

    // Click the new scene tab
    await page.locator(`[data-testid="scene-tab-${newId}"]`).click();

    // The current scene is dirty (unsaved changes): the app asks the user
    // via the UnsavedChangesDialog. Discard to proceed with the switch.
    const unsaved = page.locator('[data-testid="unsaved-dialog"]');
    await unsaved.waitFor({ state: "visible", timeout: 3_000 }).catch(() => {});
    if (await unsaved.isVisible().catch(() => false)) {
      // TASK-118: the dialog exposes the modal contract (role,
      // aria-modal, accessible name) and moves focus to Cancel.
      // The attributes live on the inner .dialog element, not on
      // the data-testid overlay wrapper.
      const modal = page.getByRole("dialog", { name: "Unsaved Changes" });
      await expect(modal).toBeVisible();
      await expect(modal).toHaveAttribute("role", "dialog");
      await expect(modal).toHaveAttribute("aria-modal", "true");
      await expect
        .poll(
          async () =>
            page.evaluate(
              () => document.activeElement?.getAttribute("data-testid") ?? null,
            ),
          { timeout: 10_000 },
        )
        .toBe("unsaved-cancel-btn");
      await page.locator('[data-testid="unsaved-discard-btn"]').click();
    }

    // Wait for switch to complete
    await page.waitForFunction(
      (expected: string) => (window as any).__editorTest__.get_current_scene_id() === expected,
      newId,
      { timeout: 5000 },
    );

    const currentId = await page.evaluate(() =>
      (window as any).__editorTest__.get_current_scene_id(),
    );
    expect(currentId).toBe(newId);
    expect(currentId).not.toBe(initialId);
  });

  test("create entity in scene A, switch to B, switch back to A → entity still there", async ({
    page,
  }) => {
    await page.evaluate(() => (window as any).__editorTest__.load_project());

    // Get scene A
    const sceneA = await page.evaluate(() => {
      const scenes = (window as any).__editorTest__.list_scenes_extended();
      return scenes.find((s: any) => s.is_active);
    });

    // Create a second scene
    const sceneBId = await page.evaluate(() =>
      (window as any).__editorTest__.scene_create("Scene B"),
    );

    // Go back to scene A
    await page.evaluate(
      (id: string) => (window as any).__editorTest__.scene_switch(id),
      sceneA.id,
    );

    // Add an entity to scene A (command name is CreateEntity; AddEntity
    // was the pre-kernel variant)
    await page.evaluate(() => {
      (window as any).__editorTest__.dispatch_command(
        JSON.stringify({
          command: {
            type: "CreateEntity",
            id: "player-1",
            name: "Player",
            components: [],
          },
          metadata: { authorship: "user", timestamp: Date.now() },
        }),
      );
    });

    // Verify entity exists in scene A (get_scene_snapshot returns JSON)
    let snapA = JSON.parse(
      await page.evaluate(() => (window as any).__editorTest__.get_scene_snapshot()),
    );
    const entityInA = snapA.entities.find((e: any) => e.name === "Player");
    expect(entityInA).toBeDefined();

    // Switch to scene B (dirty prompt: discard)
    const switchB = await page.evaluate(
      (id: string) => (window as any).__editorTest__.scene_switch(id),
      sceneBId,
    );
    if (switchB.dirtyPromptRequired) {
      await page.evaluate(
        (id: string) => (window as any).__editorTest__.scene_switch_commit(id),
        sceneBId,
      );
    }
    snapA = JSON.parse(
      await page.evaluate(() => (window as any).__editorTest__.get_scene_snapshot()),
    );
    // Scene B should be empty
    expect(snapA.entities).toHaveLength(0);

    // Switch back to scene A (dirty prompt: discard — the in-memory doc
    // with Player survives the discard)
    const switchBack = await page.evaluate(
      (id: string) => (window as any).__editorTest__.scene_switch(id),
      sceneA.id,
    );
    if (switchBack.dirtyPromptRequired) {
      await page.evaluate(
        (id: string) => (window as any).__editorTest__.scene_switch_commit(id),
        sceneA.id,
      );
    }

    // Verify entity is still there
    const snapBack = JSON.parse(
      await page.evaluate(() => (window as any).__editorTest__.get_scene_snapshot()),
    );
    const entityStillThere = snapBack.entities.find(
      (e: any) => e.name === "Player",
    );
    expect(entityStillThere).toBeDefined();
  });

  test("cannot delete last scene — delete button absent or no-op", async ({
    page,
  }) => {
    await page.evaluate(() => (window as any).__editorTest__.load_project());

    // Get the single scene id
    const scenes = await page.evaluate(() =>
      (window as any).__editorTest__.list_scenes_extended(),
    );
    const lastId = scenes[0].id;

    // Attempt to delete — the kernel rejects with LAST_SCENE; the scene
    // must stay intact.
    await page.evaluate((id: string) => {
      try {
        (window as any).__editorTest__.scene_delete(id);
      } catch {
        // expected: LAST_SCENE guard
      }
    }, lastId);

    const scenesAfter = await page.evaluate(() =>
      (window as any).__editorTest__.list_scenes_extended(),
    );
    expect(scenesAfter).toHaveLength(1);
    expect(scenesAfter[0].id).toBe(lastId);
  });
});
