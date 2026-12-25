import { test, expect } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * TASK-26 — characterization for the scene-rename flow (UI path).
 *
 * The flow under slice: SceneTabs double-click / context-menu rename →
 * commitRename (trim) → AppShell → CenterDock `onRenameScene` →
 * `handlers.handleRenameScene` → `sceneRename(id, name)` service →
 * `scenes.refresh()`. Before TASK-26 no spec exercised this UI path:
 * `task15-typed-api.spec.ts` covers the raw WASM `scene_rename` binding
 * and `multi-scene.spec.ts` covers create/switch/delete-last only.
 *
 * This spec was written and run green against the pre-slice code
 * (characterization first), then re-run after the flow moved to
 * `src/features/scene/`. Tab-label assertions double as refresh
 * assertions: the label can only change once the scenes list state
 * has been refreshed from the registry.
 *
 * Run:
 *   npx playwright test tests/task26-scene-rename.spec.ts \
 *     --config=playwright.persistence.config.ts
 */

const WASM_LOAD_TIMEOUT = 120_000;

test.describe(
  "TASK-26 scene rename (UI path)",
  { tag: ["@persistence"] },
  () => {
    test.beforeEach(async ({ page }) => {
      await page.goto("/?skip-welcome=1");
      await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
        timeout: WASM_LOAD_TIMEOUT,
      });
      await waitForEditorReady(page, WASM_LOAD_TIMEOUT);

      await page.waitForFunction(
        () =>
          typeof (window as any).__editorTest__.scene_create === "function" &&
          typeof (window as any).__editorTest__.scene_rename === "function" &&
          typeof (window as any).__editorTest__.list_scenes_extended === "function",
        { timeout: WASM_LOAD_TIMEOUT },
      );

      // Bootstrap project.json in a fresh OPFS (same preamble as
      // multi-scene.spec.ts): load_project fails until a first save
      // creates the project file.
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

      // Clean state: keep the first scene, delete the rest.
      const scenes = await page.evaluate(() =>
        (window as any).__editorTest__.list_scenes_extended(),
      );
      for (const s of scenes.slice(1)) {
        await page.evaluate(
          (id: string) => (window as any).__editorTest__.scene_delete(id),
          s.id,
        );
      }
    });

    async function createSceneViaBridge(
      page: import("@playwright/test").Page,
      name: string,
    ): Promise<string> {
      return page.evaluate(
        (n: string) => (window as any).__editorTest__.scene_create(n),
        name,
      );
    }

    test("double-click tab + Enter renames scene and refreshes tab label", async ({
      page,
    }) => {
      const sceneId = await createSceneViaBridge(page, "Task26Before");

      const tab = page.locator(`[data-testid="scene-tab-${sceneId}"]`);
      await expect(tab).toBeVisible();
      await tab.dblclick();

      const input = page.locator(".scene-tab-rename-input");
      await expect(input).toBeVisible();
      await input.fill("Task26After");
      await input.press("Enter");

      // Registry is the ground truth…
      await page.waitForFunction(
        async () => {
          const scenes = await (window as any).__editorTest__.list_scenes_extended();
          return scenes.some((s: any) => s.name === "Task26After");
        },
        undefined,
        { timeout: 5_000 },
      );
      const names = await page.evaluate(async () =>
        ((await (window as any).__editorTest__.list_scenes_extended()) as any[]).map(
          (s) => s.name,
        ),
      );
      expect(names).toContain("Task26After");
      expect(names).not.toContain("Task26Before");

      // …and the tab label follows, which requires scenes.refresh().
      // Note: scene ids are name-derived (scene_create returns the name
      // as id), so the tab testid changes with the rename — resolve the
      // post-rename id from the registry first.
      const renamedId = await page.evaluate(async () => {
        const scenes = await (window as any).__editorTest__.list_scenes_extended();
        return scenes.find((s: any) => s.name === "Task26After")?.id;
      });
      expect(renamedId).toBeTruthy();
      await expect(
        page.locator(`[data-testid="scene-tab-${renamedId}"] .scene-tab-name`),
      ).toHaveText("Task26After");
    });

    test("context-menu Rename + Enter renames scene", async ({ page }) => {
      const sceneId = await createSceneViaBridge(page, "Task26MenuBefore");

      const tab = page.locator(`[data-testid="scene-tab-${sceneId}"]`);
      await expect(tab).toBeVisible();
      await tab.click({ button: "right" });

      await page
        .locator(".scene-tab-context-menu button", { hasText: "Rename" })
        .click();

      const input = page.locator(".scene-tab-rename-input");
      await expect(input).toBeVisible();
      await input.fill("Task26MenuAfter");
      await input.press("Enter");

      // Scene ids are name-derived, so the tab testid changes on rename.
      const renamedId = await page.evaluate(async () => {
        const scenes = await (window as any).__editorTest__.list_scenes_extended();
        return scenes.find((s: any) => s.name === "Task26MenuAfter")?.id;
      });
      expect(renamedId).toBeTruthy();
      await expect(
        page.locator(`[data-testid="scene-tab-${renamedId}"] .scene-tab-name`),
      ).toHaveText("Task26MenuAfter");

      const names = await page.evaluate(async () =>
        ((await (window as any).__editorTest__.list_scenes_extended()) as any[]).map(
          (s) => s.name,
        ),
      );
      expect(names).toContain("Task26MenuAfter");
      expect(names).not.toContain("Task26MenuBefore");
    });
  },
);
