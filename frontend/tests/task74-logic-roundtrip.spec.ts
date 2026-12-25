/**
 * TASK-74 — Logic round-trip: save after entering/exiting Logic mode,
 * visible error when no Scene Asset is open, docks restored on exit.
 *
 * Origin: the automated UX walkthrough (2026-12-13, caveat "degraded
 * state") observed, after a Logic cycle, (a) File > Save Scene never
 * showing its modal and only an `AssetNotOpenError` pageerror in the
 * console, and (b) the RecipePicker trapped in the Outline dock with
 * no visible button to leave Logic mode. Clean-flow persistence
 * (task41) already passed; this spec covers the Logic branch.
 *
 * Root causes pinned by the RED run of this spec (see git history /
 * delivery report):
 *  1. `AppShell` routed Save to the Scene-Asset saver for EVERY mode
 *     except `scene` (`editorMode === "scene" ? handleSave :
 *     handleAssetSave`). In Logic mode (no Scene Asset open) that
 *     calls `save_scene_asset`, which throws "No asset open".
 *  2. `handleAssetSave` had no try/catch, so that rejection became an
 *     unhandled pageerror: no toast, no modal, no recovery.
 *  3. `ModeContextBar` rendered no action at all in Logic mode (no
 *     Back button), so leaving Logic had no visible affordance and
 *     test/bridge exits could leave the editor apparently trapped.
 *
 * error surface (AC2): the asset-save failure now toasts a visible
 * error (`toast-error`, role="status") whose message names the
 * "No asset open" cause and the recovery (Back to Scene / reopen an
 * asset). Test 3 exercises the still-visible Back button as the
 * recovery action and asserts landing back in Scene mode.
 *
 * Test 3 provocation note: reaching "asset save with nothing open"
 * through purely visible controls is not currently possible (the
 * asset-authoring surface only exists while an asset is open in the
 * backend slot), so after opening a real asset through the Project
 * Browser the spec closes the backend slot via the real
 * `close_scene_asset` bridge (state manipulation, documented here)
 * and then presses the real toolbar Save button. Everything else is
 * driven through visible controls.
 *
 * Config: playwright.task74.config.ts (port 5251).
 *
 * @full — needs the WASM engine + OPFS, like task41.
 */

import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import {
  snapshot,
  dismissOnboardingIfVisible,
  openMenu,
  saveSceneViaUi,
  loadProjectViaUi,
} from "./helpers/canonical-ui";

const WASM_LOAD_TIMEOUT = 120_000;

function trackPageErrors(page: Page): string[] {
  const errors: string[] = [];
  page.on("pageerror", (err) => errors.push(String(err)));
  return errors;
}

function assetNotOpenErrors(errors: string[]): string[] {
  return errors.filter(
    (e) => e.includes("AssetNotOpenError") || e.includes("No asset open"),
  );
}

async function boot(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.waitForFunction(
    () =>
      typeof (window as any).__editorTest__.get_scene_snapshot === "function" &&
      typeof (window as any).__setEditorMode === "function",
    undefined,
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await dismissOnboardingIfVisible(page);
}

async function activeTestId(page: Page): Promise<string | null> {
  return page.evaluate(
    () => document.activeElement?.getAttribute("data-testid") ?? null,
  );
}

/** Assert real focus sits on the element named by `testId` (TASK-42 pattern). */
async function expectActive(page: Page, testId: string): Promise<void> {
  await expect.poll(() => activeTestId(page)).toBe(testId);
}

/**
 * Fill the open prompt dialog and confirm, retrying while the same
 * dialog step stays open: a re-render can reset the controlled input
 * between fill and click, which would submit an empty/wrong value.
 * Exits as soon as the dialog title changes (next step) or the dialog
 * closes, i.e. once the submit observably took effect.
 */
async function submitPromptStep(
  page: Page,
  title: string,
  value: string,
): Promise<void> {
  await expectActive(page, "prompt-dialog-input");
  const input = page.locator('[data-testid="prompt-dialog-input"]');
  const confirm = page.locator('[data-testid="prompt-dialog-confirm-btn"]');
  const error = page.locator('[data-testid="prompt-dialog-error"]');
  // Only (re)submit when the previous attempt observably did not
  // take effect: validation error shown, or the controlled input
  // lost the value to a re-render reset. While a submit is merely
  // in flight (dialog open, value intact, no error), wait: clicking
  // confirm again re-submits the same create, the duplicate rejects,
  // and the dialog wedges open (TASK-108 CI failure in task96).
  let submitted = false;
  await expect
    .poll(
      async () => {
        const currentTitle = await page
          .evaluate(
            () =>
              document.querySelector("#prompt-dialog-title")?.textContent ?? "",
          )
          .catch(() => "");
        if (currentTitle !== title) return true;
        const retry =
          !submitted ||
          (await error.isVisible().catch(() => false)) ||
          (await input.inputValue().catch(() => "")) !== value;
        if (!retry) return false;
        await input.fill(value);
        if ((await input.inputValue().catch(() => "")) !== value) return false;
        // Only a click that actually landed counts as submitted: a
        // timeout here means the button was not actionable yet (the
        // controlled value had not flushed), so the next poll retries.
        const landed = await confirm
          .click({ timeout: 2_000 })
          .then(() => true)
          .catch(() => false);
        if (landed) submitted = true;
        return false;
      },
      // 120s (TASK-121 local-authority calibration): the create submit
      // round-trip through the dev WASM exceeded 30s, then 60s, under
      // machine contention from unrelated sealed PipelineK test runs
      // sharing this host (task96/task98 timeouts; both pass isolated).
      // The predicate still requires real dialog closure — no assertion
      // weakened.
      { timeout: 120_000 },
    )
    .toBe(true);
}

/** Create a scene + one entity through real controls; return entity id. */
async function createSceneWithEntity(
  page: Page,
  sceneName: string,
): Promise<string> {
  await page.locator('[data-testid="scene-tab-new-btn"]').click();
  await submitPromptStep(page, "New Scene", sceneName);
  await expect(
    page.locator(`[data-testid="scene-tab-${sceneName}"]`),
  ).toBeVisible({
    timeout: 10_000,
  });

  await page.locator('[data-testid="add-entity-btn"]').click();
  await page.waitForFunction(
    () => {
      // eslint-disable-next-line @typescript-eslint/no-explicit-any
      const doc = JSON.parse((window as any).__editorTest__.get_scene_snapshot());
      return doc.entities.length === 1;
    },
    undefined,
    { timeout: 10_000 },
  );
  const created = await snapshot(page);
  return created.entities[0].id;
}

/** Tools > Logic Editor, then Start from blank graph. */
async function enterLogicBlank(page: Page): Promise<void> {
  const toolsMenu = await openMenu(page, "tools");
  await toolsMenu.locator('[data-testid="menu-item-logic-editor"]').click();
  await expect(page.locator('[data-testid="recipe-picker"]')).toBeVisible({
    timeout: 10_000,
  });
  await expect(
    page.locator('[data-testid="mode-context-bar-mode"]'),
  ).toContainText("Logic");
  await page.locator('[data-testid="recipe-blank-btn"]').click();
  await expect(page.locator('[data-testid="logic-graph-editor"]')).toBeVisible({
    timeout: 15_000,
  });
}

test.describe("TASK-74 Logic round-trip", { tag: ["@full"] }, () => {
  test("AC1+AC3 enter Logic, exit via visible Back, docks restored, save persists after reload", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors = trackPageErrors(page);
    await boot(page);

    const entityId = await createSceneWithEntity(page, "Task74 Main");
    const row = page.locator(`[data-testid="hierarchy-entity-${entityId}"]`);
    await expect(row).toBeVisible();
    await expect(page.locator('[data-testid="recipe-picker"]')).toHaveCount(0);

    await enterLogicBlank(page);

    // AC3: a visible way back must exist while in Logic mode.
    const backBtn = page.locator('[data-testid="mode-context-bar-back-btn"]');
    await expect(backBtn).toBeVisible({ timeout: 10_000 });

    await backBtn.click();
    await expect(
      page.locator('[data-testid="mode-context-bar-mode"]'),
    ).toContainText("Scene");

    // AC3: docks restored — Hierarchy back in Outline, no trapped picker.
    await expect(row).toBeVisible({ timeout: 10_000 });
    await expect(page.locator('[data-testid="recipe-picker"]')).toHaveCount(0);
    await expect(
      page.locator('[data-testid="logic-graph-editor"]'),
    ).toHaveCount(0);

    // AC1: File > Save Scene shows the modal and persists across reload.
    await saveSceneViaUi(page, "Task74 Main");

    await page.reload();
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    await loadProjectViaUi(page);
    await expect(row).toBeVisible({ timeout: 15_000 });

    expect(assetNotOpenErrors(pageErrors), "no AssetNotOpen pageerror").toEqual(
      [],
    );
  });

  test("AC1 File > Save Scene while in Logic mode opens the scene save modal", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors = trackPageErrors(page);
    await boot(page);

    await createSceneWithEntity(page, "Task74 LogicSave");
    await enterLogicBlank(page);

    const dropdown = await openMenu(page, "file");
    await dropdown.locator('[data-testid="save-btn"]').click();
    const input = page.locator('[data-testid="save-scene-name-input"]');
    await expect(input).toBeVisible({ timeout: 10_000 });
    await expectActive(page, "save-scene-name-input");
    // Fill + verify + confirm, retrying while the modal stays open; a
    // re-render reset between fill and click must not save a stale name.
    await expect
      .poll(
        async () => {
          const title = await page
            .evaluate(
              () =>
                document.querySelector("#save-scene-title")?.textContent ?? "",
            )
            .catch(() => "");
          if (title !== "Save Scene") return true;
          await input.fill("Task74 LogicSave");
          if ((await input.inputValue().catch(() => "")) !== "Task74 LogicSave")
            return false;
          await page
            .locator('[data-testid="save-scene-confirm-btn"]')
            .click({ timeout: 2_000 })
            .catch(() => undefined);
          return false;
        },
        { timeout: 30_000 },
      )
      .toBe(true);
    await expect(page.locator('[data-testid="save-scene-modal"]')).toHaveCount(
      0,
    );
    await expect(page.locator('[data-testid="toast-success"]')).toBeVisible({
      timeout: 10_000,
    });
    await expect(page.locator('[data-testid="toast-success"]')).toContainText(
      'Saved scene "Task74 LogicSave"',
    );

    expect(assetNotOpenErrors(pageErrors), "no AssetNotOpen pageerror").toEqual(
      [],
    );
  });

  test("AC2 asset save with no asset open shows a visible error with recovery, no pageerror", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors = trackPageErrors(page);
    await boot(page);

    // Open a real Scene Asset through the Project Browser (task41 flow).
    await page.locator('button[aria-label="Open command palette"]').click();
    const paletteInput = page.locator('[data-testid="command-palette-input"]');
    await expect(paletteInput).toBeVisible({ timeout: 10_000 });
    await expectActive(page, "command-palette-input");
    await paletteInput.fill("Open Project Browser");
    await expect(paletteInput).toHaveValue("Open Project Browser");
    const paletteItem = page.locator(
      '[data-testid="command-palette-item-view.open-browser"]',
    );
    await expect(paletteItem).toBeVisible({ timeout: 10_000 });
    await paletteItem.click();
    await expect(
      page.locator('[data-testid="project-asset-browser"]'),
    ).toBeVisible({
      timeout: 10_000,
    });
    await page.locator('[data-testid="create-asset-btn"]').click();
    await submitPromptStep(page, "Create Scene Asset", "task74_asset");
    await submitPromptStep(page, "Scene Asset Role", "level");
    await page.waitForFunction(
      () => {
        // eslint-disable-next-line @typescript-eslint/no-explicit-any
        const catalog = JSON.parse(
          (window as any).__editorTest__.get_scene_asset_catalog_json(),
        );
        return (
          Array.isArray(catalog) &&
          catalog.some(
            (e: { logical_path: string }) => e.logical_path === "task74_asset",
          )
        );
      },
      undefined,
      { timeout: 15_000 },
    );
    const assetId: string = await page.evaluate(() => {
      // eslint-disable-next-line @typescript-eslint/no-explicit-any
      const catalog = JSON.parse(
        (window as any).__editorTest__.get_scene_asset_catalog_json(),
      );
      return catalog.find(
        (e: { logical_path: string }) => e.logical_path === "task74_asset",
      )?.asset_id;
    });
    expect(assetId).toBeTruthy();
    await page
      .locator(`[data-testid="asset-row-${assetId}"]`)
      .locator('[data-testid="asset-open-btn"]')
      .click();
    await expect(
      page.locator('[data-testid="asset-authoring-view"]'),
    ).toBeVisible({
      timeout: 10_000,
    });
    await expect(
      page.locator('[data-testid="mode-context-bar-mode"]'),
    ).toContainText("Asset Authoring");

    // Provoke "save with nothing open": close the backend slot through
    // the real bridge (documented state manipulation — see header),
    // then press the real toolbar Save button.
    await page.evaluate(() => {
      // eslint-disable-next-line @typescript-eslint/no-explicit-any
      (window as any).__editorTest__.close_scene_asset();
    });
    // Real surface: File > Save Scene (the toolbar Save button sits
    // outside the viewport in asset-authoring mode and Playwright
    // refuses to click it — observed in the RED run).
    const dropdown = await openMenu(page, "file");
    await dropdown.locator('[data-testid="save-btn"]').click();

    // AC2: the failure is visible in the UI, not only a pageerror.
    const toast = page.locator('[data-testid="toast-error"]');
    await expect(toast).toBeVisible({ timeout: 10_000 });
    await expect(toast).toContainText(/no asset open/i);

    // AC2 recovery: the visible Back action leaves the dead-end safely.
    const backBtn = page.locator('[data-testid="mode-context-bar-back-btn"]');
    await expect(backBtn).toBeVisible();
    await backBtn.click();
    await expect(
      page.locator('[data-testid="mode-context-bar-mode"]'),
    ).toContainText("Scene", { timeout: 10_000 });

    expect(assetNotOpenErrors(pageErrors), "no AssetNotOpen pageerror").toEqual(
      [],
    );
  });
});
