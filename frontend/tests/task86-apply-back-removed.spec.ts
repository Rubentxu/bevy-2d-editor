import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task86-apply-back-removed (TASK-86) — Apply-Back retired (option B).
 *
 * Decision evidence (inventory 2026-12-13 + code read at 0020af8):
 * the panel was mounted nowhere, its three window bridges were never
 * assigned by engine-bridge.ts, the wasm create signature took a
 * rationale and consumed the whole unfiltered buffer, and its ops
 * used the legacy UpdateComponent envelope that approval (serde
 * Command, tag="type") cannot parse. Wiring was rejected because
 * no user journey can reach an eligible delta today: baselines and
 * deltas are captured only for placed scene instances, every
 * registered builtin schema carries apply_back=Never, the TS schema
 * surface has no policy field (SchemaAuthoringPanel cannot mark a
 * type Tunable), and RuntimePreviewInspector has no Play-time value
 * editing. The Rust capability (delta buffer, policy, wasm exports,
 * tests) stays dormant by design; this spec covers only the removed
 * frontend surface plus its live neighbour (the Workbench tab).
 *
 * Config: playwright.task86.config.ts (port 5271).
 */

const WASM_LOAD_TIMEOUT = 120_000;

async function bootToEditor(page: Page): Promise<void> {
  for (let i = 0; i < 2; i++) {
    await page.goto("/?skip-welcome=1");
    await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
      timeout: WASM_LOAD_TIMEOUT,
    });
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  }
  await page.waitForFunction(
    () => typeof (window as any).__editorTest__.load_scene_json === "function",
    undefined,
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.waitForTimeout(1500);
}

test.describe("TASK-86 apply-back removal", () => {
  test("no apply-back surface remains and the workbench tab still opens", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    await bootToEditor(page);

    // Removed panel: no testid hooks, no heading, no create button.
    await expect(page.locator('[data-testid="apply-back-panel"]')).toHaveCount(
      0,
    );
    await expect(
      page.locator('[data-testid="create-change-set-button"]'),
    ).toHaveCount(0);
    await expect(page.getByText("Apply-Back", { exact: true })).toHaveCount(0);

    // Removed window bridges: engine-bridge never assigned them and
    // the gateway types are gone with the panel.
    const bridgeTypes = await page.evaluate(() => ({
      get_runtime_deltas_wasm: typeof (window as any).get_runtime_deltas_wasm,
      create_apply_back_change_set_wasm: typeof (window as any)
        .create_apply_back_change_set_wasm,
      get_tunable_baselines_wasm: typeof (window as any)
        .get_tunable_baselines_wasm,
      scene_submit_change_set: typeof (window as any).scene_submit_change_set,
    }));
    expect(bridgeTypes).toEqual({
      get_runtime_deltas_wasm: "undefined",
      create_apply_back_change_set_wasm: "undefined",
      get_tunable_baselines_wasm: "undefined",
      scene_submit_change_set: "undefined",
    });

    // Live neighbour intact: the BottomDock Workbench tab (where an
    // apply-back ChangeSet would have landed) still opens and polls.
    await page.locator("button", { hasText: "Workbench" }).first().click();
    await expect(page.locator('[data-testid="change-workbench"]')).toBeVisible({
      timeout: 30_000,
    });
  });
});
