/**
 * TASK-52 — hydrate OPFS distinguishes essential files from optional ones.
 *
 * A failed read during hydrate must not be silently skipped for
 * `project.json` or a manifest-referenced scene: hydration fails, the
 * existing init-error surface (engine-init-error + retry) names the
 * path, and the durable OPFS state is untouched, so a clean reload
 * recovers the last valid state. A failed read of an optional file
 * (dock-prefs.json) is logged/recorded and the editor still starts.
 *
 * Fault injection uses the dev-only `simulate-hydrate-read-failure`
 * hook in engine-bridge.ts (same pattern as `simulate-init-failure`),
 * which fails binary reads of the named path; hydrate reads through
 * `opfs_load_binary`.
 *
 * @persistence — OPFS state across reloads is the scenario.
 */

import { test, expect } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

const MANIFEST = JSON.stringify({
  version: "0.1",
  name: "Task52 Fixture",
  scenes: ["main"],
  schemas: [],
  scene_assets: [],
  worlds: [],
});

const SCENE_BODY = JSON.stringify({
  version: "0.1",
  scene_id: "task52-main",
  name: "main",
  entities: [],
  instances: {},
});

const SCENE_PATH = "scenes/main.scene.json";

/** Plant manifest + referenced scene + optional prefs into OPFS. */
async function plantProject(page: import("@playwright/test").Page) {
  await page.evaluate(
    async (files: Record<string, string>) => {
      for (const [path, contents] of Object.entries(files)) {
        // eslint-disable-next-line @typescript-eslint/no-explicit-any
        const r = await (window as any).opfs_save_file(path, contents);
        if (!r?.ok) throw new Error(`plant failed for ${path}: ${r?.error}`);
      }
    },
    {
      "project.json": MANIFEST,
      [SCENE_PATH]: SCENE_BODY,
      "dock-prefs.json": "{}",
    },
  );
}

test.describe("TASK-52 hydrate read-failure classification", { tag: ["@persistence"] }, () => {
  test("unreadable referenced scene fails init with named error; clean reload recovers last valid state", async ({
    page,
  }) => {
    await page.goto("/?skip-welcome=1");
    await waitForEditorReady(page);
    await plantProject(page);

    // Reload with the referenced scene read injected as failing.
    await page.goto(
      `/?skip-welcome=1&simulate-hydrate-read-failure=${encodeURIComponent(SCENE_PATH)}`,
    );
    const errorBox = page.getByTestId("engine-init-error");
    await expect(errorBox).toBeVisible({ timeout: 30_000 });
    await expect(errorBox).toContainText(SCENE_PATH);
    await expect(errorBox).toContainText("essential");
    await expect(page.getByTestId("engine-retry-btn")).toBeVisible();
    expect(await page.evaluate(() => (window as any).__bevyEngineStarted)).not.toBe(true);
    expect(
      await page.evaluate(() => (window as any).__editorTest__.engineInitState()),
    ).toBe("failed");

    // Durable state untouched by the failed hydrate: plant still readable
    // through the raw OPFS bridge (text path is not the injected one).
    const durable = await page.evaluate(async (p) => {
      // eslint-disable-next-line @typescript-eslint/no-explicit-any
      return (window as any).opfs_load_file(p);
    }, SCENE_PATH);
    expect(durable?.ok).toBe(true);
    expect(JSON.parse(durable.value).scene_id).toBe("task52-main");

    // Clean reload (no injected failure): last valid state loads.
    await page.goto("/?skip-welcome=1");
    await waitForEditorReady(page, 90_000);
    await page.evaluate(() => (window as any).__editorTest__.load_project());
    const scenes = await page.evaluate(() => (window as any).__editorTest__.list_scenes());
    expect(JSON.stringify(scenes)).toContain("main");
  });

  test("unreadable optional file does not block startup", async ({ page }) => {
    await page.goto("/?skip-welcome=1");
    await waitForEditorReady(page);
    await plantProject(page);

    await page.goto(
      "/?skip-welcome=1&simulate-hydrate-read-failure=dock-prefs.json",
    );
    await waitForEditorReady(page, 90_000);
    expect(
      await page.evaluate(() => (window as any).__editorTest__.engineInitState()),
    ).toBe("ready");
    await page.evaluate(() => (window as any).__editorTest__.load_project());
    const scenes = await page.evaluate(() => (window as any).__editorTest__.list_scenes());
    expect(JSON.stringify(scenes)).toContain("main");
  });
});
