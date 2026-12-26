/**
 * TASK-28 — Unify document navigation + dirty guards (consolidates
 * the TASK-27 ADAPT prototype over the validated journey).
 *
 * AC2: change/create/close never loses changes and never selects
 * the wrong document — every switch path (document tab click,
 * Ctrl+1..4, command palette, menus, scene tabs, open-other-asset,
 * close tab/scene, `__setEditorMode` bridge) funnels through the
 * single guarded request in useSceneHandlers. Deferred targets
 * land on the intended document after Save/Discard; Cancel stays.
 *
 * AC3: play/world are modes, not documents — entering play creates
 * no document tab and Stop returns to the pre-play document with
 * the selection intact.
 *
 * Close semantics: dirty document close asks (asset/code dialogs,
 * dirty scene delete confirm); clean close is one action; a closed
 * tab disappears and stale Ctrl+1..4 cannot resurrect it.
 *
 * Falsation: removing the asset guard condition in `requestMode`
 * makes the palette/bridge journeys fail (dialog never appears,
 * mode switches silently); removing the close-tab deferral makes
 * the dirty-close journey fail (tab vanishes with no dialog).
 */
import { expect, Page, test } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { openMenu } from "./helpers/canonical-ui";

const WASM_LOAD_TIMEOUT = 120_000;

async function activeTestId(page: Page): Promise<string | null> {
  return page.evaluate(
    () => document.activeElement?.getAttribute("data-testid") ?? null,
  );
}

async function expectActive(page: Page, testId: string): Promise<void> {
  await expect.poll(() => activeTestId(page)).toBe(testId);
}
const ENT_A = "task28_ent_a";
const ENT_B = "task28_ent_b";

async function bootstrap(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.waitForFunction(
    () =>
      typeof (window as any).__editorTest__.create_scene_asset === "function" &&
      typeof (window as any).__editorTest__.open_scene_asset === "function" &&
      typeof (window as any).__editorTest__.dispatch_asset_command === "function" &&
      typeof (window as any).__editorTest__.get_asset_log_state === "function" &&
      typeof (window as any).__editorTest__.dispatch_command === "function" &&
      typeof (window as any).__editorTest__.scene_create === "function" &&
      typeof (window as any).__editorTest__.get_current_scene_id === "function",
    { timeout: WASM_LOAD_TIMEOUT },
  );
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
  await page.waitForTimeout(600);
}

async function createSceneEntities(page: Page): Promise<void> {
  await page.evaluate(
    async ([a, b]) => {
      const w = window as any;
      for (const [id, name] of [
        [a, "Task28 Alpha"],
        [b, "Task28 Beta"],
      ] as const) {
        await (w as any).__editorTest__.dispatch_command(
          JSON.stringify({
            command: {
              type: "CreateEntity",
              id,
              name,
              components: [{ type_id: "editor.Name", values: { name } }],
            },
            metadata: { authorship: "test", timestamp: Date.now() },
          }),
        );
      }
    },
    [ENT_A, ENT_B] as const,
  );
  await expect(
    page.locator(`[data-testid="hierarchy-entity-${ENT_A}"]`),
  ).toBeVisible({ timeout: 15_000 });
}

async function mode(page: Page): Promise<string> {
  return page.evaluate(
    () => (window as any).__editorTest__?.getEditorMode?.() ?? "unknown",
  );
}

async function setMode(page: Page, m: string): Promise<void> {
  await page.evaluate((mm) => (window as any).__setEditorMode?.(mm), m);
  await page.waitForTimeout(400);
}

async function createAsset(page: Page, name: string): Promise<string> {
  return page.evaluate(async (n) => {
    const w = window as any;
    const before = new Set(
      JSON.parse(await (w as any).__editorTest__.get_scene_asset_catalog_json()).map(
        (e: any) => e.asset_id,
      ),
    );
    await (w as any).__editorTest__.create_scene_asset(n, "actor");
    for (let i = 0; i < 50; i++) {
      const list = JSON.parse(await (w as any).__editorTest__.get_scene_asset_catalog_json());
      const entry = list.find((e: any) => !before.has(e.asset_id));
      if (entry) return entry.asset_id as string;
      await new Promise((r) => setTimeout(r, 100));
    }
    throw new Error(`asset ${n} never entered catalog`);
  }, name);
}

async function assetLog(page: Page): Promise<any> {
  return page.evaluate(async () => {
    const raw = await (window as any).__editorTest__.get_asset_log_state();
    return typeof raw === "string" ? JSON.parse(raw) : raw;
  });
}

async function dirtyEditAsset(page: Page, entityName: string): Promise<void> {
  await page.evaluate(async (name) => {
    await (window as any).__editorTest__.dispatch_asset_command(
      JSON.stringify({
        type: "AddEntity",
        local_id: `e_${name}`,
        name,
        local_path: "/task28",
        components: [],
      }),
    );
  }, entityName);
  await page.waitForFunction(
    () => {
      const el = document.querySelector(
        '[data-testid="mode-context-bar-dirty"]',
      );
      return el?.textContent?.includes("●") ?? false;
    },
    { timeout: 10_000 },
  );
}

async function openAssetViaBrowser(page: Page, assetId: string): Promise<void> {
  await setMode(page, "asset-authoring");
  await expect(
    page.locator('[data-testid="project-asset-browser"]'),
  ).toBeVisible({ timeout: 10_000 });
  await page
    .locator(
      `[data-testid="asset-row-${assetId}"] [data-testid="asset-open-btn"]`,
    )
    .click();
  await expect(
    page.locator('[data-testid="asset-authoring-view"]'),
  ).toBeVisible({ timeout: 10_000 });
}

async function assetEntityNames(
  page: Page,
  assetId: string,
): Promise<string[]> {
  return page.evaluate(async (id) => {
    const w = window as any;
    await (w as any).__editorTest__.open_scene_asset(id);
    const doc = JSON.parse(await (w as any).__editorTest__.get_asset_document_json());
    return (doc.entities ?? []).map((e: any) => e.name);
  }, assetId);
}

async function createSceneBackend(page: Page, name: string): Promise<string> {
  return page.evaluate(async (n) => {
    const w = window as any;
    return String(await (w as any).__editorTest__.scene_create(n));
  }, name);
}

async function currentSceneId(page: Page): Promise<string> {
  return page.evaluate(async () => {
    const w = window as any;
    const raw = await (w as any).__editorTest__.list_scenes_extended();
    const list = typeof raw === "string" ? JSON.parse(raw) : raw;
    return String(list.find((s: any) => s.is_active)?.id ?? "");
  });
}

async function sceneCount(page: Page): Promise<number> {
  return page.evaluate(async () => {
    const w = window as any;
    const raw = await (w as any).__editorTest__.list_scenes_extended();
    const list = typeof raw === "string" ? JSON.parse(raw) : raw;
    return list.length as number;
  });
}

// The unsaved-changes dialogs do not move focus into the dialog on
// open, so their flows assert visibility only; the prompt and confirm
// dialog flows assert initial focus via expectActive.
async function expectAssetDialog(page: Page): Promise<void> {
  await expect(
    page.locator('[data-testid="asset-unsaved-dialog"]'),
  ).toBeVisible({
    timeout: 10_000,
  });
}

/**
 * TASK-118 modal focus contract: role=dialog + aria-modal, an
 * accessible name from the title, and initial focus on the Cancel
 * button (safe default) inside the dialog.
 */
async function expectModalFocusContract(
  page: Page,
  titleText: string,
  cancelTestId: string,
): Promise<void> {
  // role/aria-modal live on the inner .dialog element (the
  // data-testid overlay wrapper carries neither).
  const dialog = page.getByRole("dialog", { name: titleText });
  await expect(dialog).toBeVisible({ timeout: 10_000 });
  await expect(dialog).toHaveAttribute("role", "dialog");
  await expect(dialog).toHaveAttribute("aria-modal", "true");
  await expect
    .poll(() => activeTestId(page), { timeout: 10_000 })
    .toBe(cancelTestId);
}

test.describe(
  "TASK-28 AC2 — guarded document switching",
  {
    tag: ["@domain"],
  },
  () => {
    test.beforeEach(async ({ page }) => {
      await bootstrap(page);
      await createSceneEntities(page);
    });

    test("Ctrl+2 from dirty asset: blocked, Cancel stays dirty, Save lands on intended Logic tab and persists edit", async ({
      page,
    }) => {
      // Register the logic tab (clean visit), then return to scene.
      const toolsMenu = await openMenu(page, "tools");
      await toolsMenu.locator('[data-testid="menu-item-logic-editor"]').click();
      await expect(
        page.locator('[data-testid="task27-doc-tab-logic"]'),
      ).toBeVisible({ timeout: 10_000 });
      await page.locator('[data-testid="task27-doc-tab-scene"]').click();
      await expect(
        page.locator('[data-testid="mode-context-bar-mode"]'),
      ).toContainText("Scene");

      const assetA = await createAsset(page, "Task28CtrlA");
      await openAssetViaBrowser(page, assetA);
      await dirtyEditAsset(page, "CtrlGuardedEdit");

      // Tabs now: [scene, logic, asset-authoring] — Ctrl+2 = logic.
      await page.keyboard.press("Control+2");
      await expectAssetDialog(page);
      expect(await mode(page)).toBe("asset-authoring");

      await page.locator('[data-testid="asset-unsaved-cancel-btn"]').click();
      await expect(
        page.locator('[data-testid="asset-unsaved-dialog"]'),
      ).toBeHidden();
      expect(await mode(page)).toBe("asset-authoring");
      expect((await assetLog(page)).size).toBeGreaterThan(0);

      await page.keyboard.press("Control+2");
      await expectAssetDialog(page);
      await page.locator('[data-testid="asset-unsaved-save-btn"]').click();
      await expect(
        page.locator('[data-testid="mode-context-bar-mode"]'),
      ).toContainText("Logic", { timeout: 10_000 });
      expect(await assetEntityNames(page, assetA)).toContain("CtrlGuardedEdit");
    });

    test("command palette bypass closed: Open Logic Editor from dirty asset is blocked; Discard lands Logic and drops edit by choice", async ({
      page,
    }) => {
      const assetA = await createAsset(page, "Task28PalA");
      await openAssetViaBrowser(page, assetA);
      await dirtyEditAsset(page, "PaletteEdit");

      await page.keyboard.press("Control+k");
      await expect(page.locator('[data-testid="command-palette"]')).toBeVisible(
        {
          timeout: 10_000,
        },
      );
      await page
        .locator('[data-testid="command-palette-item-view.open-logic"]')
        .click();
      await expectAssetDialog(page);
      expect(await mode(page)).toBe("asset-authoring");

      await page.locator('[data-testid="asset-unsaved-discard-btn"]').click();
      await expect(
        page.locator('[data-testid="mode-context-bar-mode"]'),
      ).toContainText("Logic", { timeout: 10_000 });
      expect(await assetEntityNames(page, assetA)).not.toContain("PaletteEdit");
    });

    test("bridge guarded: __setEditorMode from dirty asset is blocked; Cancel stays; Save via bridge lands Logic", async ({
      page,
    }) => {
      const assetA = await createAsset(page, "Task28BridgeA");
      await openAssetViaBrowser(page, assetA);
      await dirtyEditAsset(page, "BridgeEdit");

      await setMode(page, "scene");
      await expectAssetDialog(page);
      expect(await mode(page)).toBe("asset-authoring");

      await page.locator('[data-testid="asset-unsaved-cancel-btn"]').click();
      await expect(
        page.locator('[data-testid="asset-unsaved-dialog"]'),
      ).toBeHidden();
      expect(await mode(page)).toBe("asset-authoring");

      await setMode(page, "logic");
      await expectAssetDialog(page);
      await page.locator('[data-testid="asset-unsaved-save-btn"]').click();
      await expect(
        page.locator('[data-testid="mode-context-bar-mode"]'),
      ).toContainText("Logic", { timeout: 10_000 });
      expect(await mode(page)).toBe("logic");
      expect(await assetEntityNames(page, assetA)).toContain("BridgeEdit");
    });

    test("second asset via Save: lands on B, A persisted (not silently dropped)", async ({
      page,
    }) => {
      const assetA = await createAsset(page, "Task28FirstA");
      const assetB = await createAsset(page, "Task28SecondB");
      await openAssetViaBrowser(page, assetA);
      await dirtyEditAsset(page, "FirstSavedEdit");

      await page
        .locator(
          `[data-testid="asset-row-${assetB}"] [data-testid="asset-open-btn"]`,
        )
        .click();
      await expectAssetDialog(page);
      await expect(
        page.locator('[data-testid="authoring-asset-name"]'),
      ).toContainText(/task28firsta/i);

      await page.locator('[data-testid="asset-unsaved-save-btn"]').click();
      await expect(
        page.locator('[data-testid="authoring-asset-name"]'),
      ).toContainText(/task28secondb/i, { timeout: 10_000 });
      expect(await assetEntityNames(page, assetA)).toContain("FirstSavedEdit");
    });

    test("TASK-118 modal focus contract: asset dialog traps Tab/Shift+Tab, Escape cancels and restores focus to the opener", async ({
      page,
    }) => {
      // Register the logic tab so Ctrl+2 targets it (tabs become
      // [scene, logic, asset-authoring], as in the first test).
      const toolsMenu = await openMenu(page, "tools");
      await toolsMenu.locator('[data-testid="menu-item-logic-editor"]').click();
      await expect(
        page.locator('[data-testid="task27-doc-tab-logic"]'),
      ).toBeVisible({ timeout: 10_000 });
      await page.locator('[data-testid="task27-doc-tab-scene"]').click();
      await expect(
        page.locator('[data-testid="mode-context-bar-mode"]'),
      ).toContainText("Scene");

      const assetA = await createAsset(page, "Task28FocusA");
      await openAssetViaBrowser(page, assetA);
      await dirtyEditAsset(page, "FocusContractEdit");

      // Focus a persistent element first: Escape must return focus
      // to it (the dialog opener) on close.
      const tabClose = page.locator(
        '[data-testid="task28-doc-tab-asset-authoring-close"]',
      );
      await tabClose.focus();
      await expect
        .poll(() => activeTestId(page), { timeout: 10_000 })
        .toBe("task28-doc-tab-asset-authoring-close");

      await page.keyboard.press("Control+2");
      await expectAssetDialog(page);
      await expectModalFocusContract(
        page,
        "Unsaved Scene Asset Changes",
        "asset-unsaved-cancel-btn",
      );

      // Tab trap: Cancel is the last stop, so Tab wraps to Save and
      // Shift+Tab from Save wraps back to Cancel; focus never
      // leaves the dialog.
      await page.keyboard.press("Tab");
      await expect
        .poll(() => activeTestId(page), { timeout: 10_000 })
        .toBe("asset-unsaved-save-btn");
      await page.keyboard.press("Shift+Tab");
      await expect
        .poll(() => activeTestId(page), { timeout: 10_000 })
        .toBe("asset-unsaved-cancel-btn");

      // Escape cancels (stays dirty in asset mode, like the Cancel
      // button) and restores focus to the opener.
      await page.keyboard.press("Escape");
      await expect(
        page.locator('[data-testid="asset-unsaved-dialog"]'),
      ).toBeHidden();
      expect(await mode(page)).toBe("asset-authoring");
      expect((await assetLog(page)).size).toBeGreaterThan(0);
      await expect
        .poll(() => activeTestId(page), { timeout: 10_000 })
        .toBe("task28-doc-tab-asset-authoring-close");
    });
  },
);

test.describe(
  "TASK-28 AC2 — scene tabs, create and delete",
  {
    tag: ["@domain"],
  },
  () => {
    test.beforeEach(async ({ page }) => {
      await bootstrap(page);
      await createSceneEntities(page);
    });

    test("dirty scene tab switch: dialog blocks, Cancel stays on A, Save lands on intended B", async ({
      page,
    }) => {
      const sceneA = await currentSceneId(page);
      const sceneB = await createSceneBackend(page, "Task28SceneB");
      await expect(
        page.locator(`[data-testid="scene-tab-${sceneB}"]`),
      ).toBeVisible({
        timeout: 10_000,
      });
      // Scene A is dirty (entities created in bootstrap, never saved).

      await page.locator(`[data-testid="scene-tab-${sceneB}"]`).click();
      await expect(page.locator('[data-testid="unsaved-dialog"]')).toBeVisible({
        timeout: 10_000,
      });
      // TASK-118: modal focus contract on the scene guard dialog.
      await expectModalFocusContract(
        page,
        "Unsaved Changes",
        "unsaved-cancel-btn",
      );
      expect(await currentSceneId(page)).toBe(sceneA);

      await page.locator('[data-testid="unsaved-cancel-btn"]').click();
      await expect(page.locator('[data-testid="unsaved-dialog"]')).toBeHidden();
      expect(await currentSceneId(page)).toBe(sceneA);

      await page.locator(`[data-testid="scene-tab-${sceneB}"]`).click();
      await expect(page.locator('[data-testid="unsaved-dialog"]')).toBeVisible({
        timeout: 10_000,
      });
      await page.locator('[data-testid="unsaved-save-btn"]').click();
      // expect.poll (not waitForFunction): an async waitForFunction
      // predicate can resolve before its promise settles (measured:
      // passed while backend still on A, ~300ms before commit).
      await expect
        .poll(() => currentSceneId(page), { timeout: 10_000 })
        .toBe(sceneB);
    });

    test("scene tab click from dirty asset defers: asset dialog blocks, Cancel keeps scene+asset, Discard lands intended scene in scene mode", async ({
      page,
    }) => {
      const sceneA = await currentSceneId(page);
      const sceneB = await createSceneBackend(page, "Task28SceneB2");
      const assetA = await createAsset(page, "Task28SceneTabA");
      await openAssetViaBrowser(page, assetA);
      await dirtyEditAsset(page, "SceneTabEdit");

      await page.locator(`[data-testid="scene-tab-${sceneB}"]`).click();
      await expectAssetDialog(page);
      expect(await currentSceneId(page)).toBe(sceneA);
      expect(await mode(page)).toBe("asset-authoring");

      await page.locator('[data-testid="asset-unsaved-cancel-btn"]').click();
      await expect(
        page.locator('[data-testid="asset-unsaved-dialog"]'),
      ).toBeHidden();
      expect(await currentSceneId(page)).toBe(sceneA);
      expect((await assetLog(page)).size).toBeGreaterThan(0);

      await page.locator(`[data-testid="scene-tab-${sceneB}"]`).click();
      await expectAssetDialog(page);
      await page.locator('[data-testid="asset-unsaved-discard-btn"]').click();
      await expect(
        page.locator('[data-testid="mode-context-bar-mode"]'),
      ).toContainText("Scene", { timeout: 10_000 });
      // Scene A is itself dirty (bootstrap entities), so after the
      // asset guard resolves, the scene guard prompts sequentially:
      // Discard it to land on B (never lose A silently either).
      await expect(page.locator('[data-testid="unsaved-dialog"]')).toBeVisible({
        timeout: 10_000,
      });
      await page.locator('[data-testid="unsaved-discard-btn"]').click();
      await expect
        .poll(() => currentSceneId(page), { timeout: 10_000 })
        .toBe(sceneB);
      expect(await assetEntityNames(page, assetA)).not.toContain(
        "SceneTabEdit",
      );
    });

    test("new scene (+) from dirty asset defers behind asset guard: Cancel creates nothing, Discard creates and lands in scene mode", async ({
      page,
    }) => {
      const before = await sceneCount(page);
      const assetA = await createAsset(page, "Task28NewSceneA");
      await openAssetViaBrowser(page, assetA);
      await dirtyEditAsset(page, "NewSceneGuardEdit");

      await page.locator('[data-testid="scene-tab-new-btn"]').click();
      const promptInput = page.locator('[data-testid="prompt-dialog-input"]');
      await expect(promptInput).toBeVisible({ timeout: 10_000 });
      await expectActive(page, "prompt-dialog-input");
      await promptInput.fill("Task28 Created");
      await expect(promptInput).toHaveValue("Task28 Created");
      await page.locator('[data-testid="prompt-dialog-confirm-btn"]').click();
      await expectAssetDialog(page);
      expect(await sceneCount(page)).toBe(before);

      await page.locator('[data-testid="asset-unsaved-cancel-btn"]').click();
      await expect(
        page.locator('[data-testid="asset-unsaved-dialog"]'),
      ).toBeHidden();
      expect(await sceneCount(page)).toBe(before);
      expect(await mode(page)).toBe("asset-authoring");

      await page.locator('[data-testid="scene-tab-new-btn"]').click();
      const promptInputAgain = page.locator(
        '[data-testid="prompt-dialog-input"]',
      );
      await expect(promptInputAgain).toBeVisible({ timeout: 10_000 });
      await expectActive(page, "prompt-dialog-input");
      await promptInputAgain.fill("Task28 Created");
      await expect(promptInputAgain).toHaveValue("Task28 Created");
      await page.locator('[data-testid="prompt-dialog-confirm-btn"]').click();
      await expectAssetDialog(page);
      await page.locator('[data-testid="asset-unsaved-discard-btn"]').click();
      await expect
        .poll(() => sceneCount(page), { timeout: 10_000 })
        .toBe(before + 1);
      await expect(
        page.locator('[data-testid="mode-context-bar-mode"]'),
      ).toContainText("Scene", { timeout: 10_000 });
    });

    test("delete scene: dirty asks (Cancel keeps, confirm deletes), clean deletes in one action", async ({
      page,
    }) => {
      const sceneB = await createSceneBackend(page, "Task28DelDirty");
      await expect(
        page.locator(`[data-testid="scene-tab-${sceneB}"]`),
      ).toBeVisible({
        timeout: 10_000,
      });
      // Make B dirty without switching away from A for long: switch to
      // B (A dirty prompt -> Discard), add an entity, now B is dirty.
      await page.locator(`[data-testid="scene-tab-${sceneB}"]`).click();
      await expect(page.locator('[data-testid="unsaved-dialog"]')).toBeVisible({
        timeout: 10_000,
      });
      await page.locator('[data-testid="unsaved-discard-btn"]').click();
      await expect
        .poll(() => currentSceneId(page), { timeout: 10_000 })
        .toBe(sceneB);
      await page.evaluate(async () => {
        const w = window as any;
        await (w as any).__editorTest__.dispatch_command(
          JSON.stringify({
            command: {
              type: "CreateEntity",
              id: "task28_del_ent",
              name: "DeleteMe",
              components: [],
            },
            metadata: { authorship: "test", timestamp: Date.now() },
          }),
        );
      });
      // Reliable dirty signal is the active scene log (mode bar ●);
      // the per-scene registry dot flag is transient (preview loop).
      await expect(
        page.locator('[data-testid="mode-context-bar-dirty"]'),
      ).toContainText("●", { timeout: 10_000 });

      // Dirty delete asks first. (Assert on confirm-dialog itself:
      // the wrapper div has no box around the fixed overlay.)
      await page
        .locator(`[data-testid="scene-tab-${sceneB}"]`)
        .click({ button: "right" });
      await page.locator('[data-testid="scene-tab-delete-btn"]').click();
      await expect(page.locator('[data-testid="confirm-dialog"]')).toBeVisible({
        timeout: 10_000,
      });
      await expectActive(page, "confirm-dialog-cancel-btn");
      await page.locator('[data-testid="confirm-dialog-cancel-btn"]').click();
      await expect(
        page.locator(`[data-testid="scene-tab-${sceneB}"]`),
      ).toBeVisible();

      // Confirm deletes.
      await page
        .locator(`[data-testid="scene-tab-${sceneB}"]`)
        .click({ button: "right" });
      await page.locator('[data-testid="scene-tab-delete-btn"]').click();
      await expect(page.locator('[data-testid="confirm-dialog"]')).toBeVisible({
        timeout: 10_000,
      });
      await expectActive(page, "confirm-dialog-cancel-btn");
      await page.locator('[data-testid="confirm-dialog-confirm-btn"]').click();
      await expect(
        page.locator(`[data-testid="scene-tab-${sceneB}"]`),
      ).toBeHidden({
        timeout: 10_000,
      });

      // Clean scene deletes in one action (no confirmation). A
      // freshly created scene is dirty until first save, so make C
      // current and save it (backend setup), then delete.
      const sceneC = await createSceneBackend(page, "Task28DelClean");
      await expect(
        page.locator(`[data-testid="scene-tab-${sceneC}"]`),
      ).toBeVisible({
        timeout: 10_000,
      });
      // Make C current via the backend switch (setup only; the
      // delete itself below is the real UI path under test).
      await page.evaluate(async (id) => {
        const w = window as any;
        await (w as any).__editorTest__.scene_switch(id);
      }, sceneC);
      await expect
        .poll(() => currentSceneId(page), { timeout: 10_000 })
        .toBe(sceneC);
      await page.evaluate(async () => {
        const w = window as any;
        await (w as any).__editorTest__.save_scene("Task28DelClean");
      });
      await expect
        .poll(() => sceneCount(page), { timeout: 10_000 })
        .toBeGreaterThan(0);
      await expect(
        page.locator('[data-testid="mode-context-bar-dirty"]'),
      ).toContainText("○", { timeout: 10_000 });
      await page.waitForTimeout(800);
      await page
        .locator(`[data-testid="scene-tab-${sceneC}"]`)
        .click({ button: "right" });
      await page.locator('[data-testid="scene-tab-delete-btn"]').click();
      await expect(page.locator('[data-testid="confirm-dialog"]')).toBeHidden();
      await expect(
        page.locator(`[data-testid="scene-tab-${sceneC}"]`),
      ).toBeHidden({
        timeout: 10_000,
      });
    });
  },
);

test.describe(
  "TASK-28 — close semantics, code guard, play (AC3)",
  {
    tag: ["@domain"],
  },
  () => {
    test.beforeEach(async ({ page }) => {
      await bootstrap(page);
      await createSceneEntities(page);
    });

    test("close clean logic tab: one action, tab gone, stale Ctrl+2..4 cannot resurrect it", async ({
      page,
    }) => {
      const toolsMenu = await openMenu(page, "tools");
      await toolsMenu.locator('[data-testid="menu-item-logic-editor"]').click();
      await expect(
        page.locator('[data-testid="task27-doc-tab-logic"]'),
      ).toBeVisible({ timeout: 10_000 });
      await page.locator('[data-testid="task27-doc-tab-scene"]').click();
      await expect(
        page.locator('[data-testid="mode-context-bar-mode"]'),
      ).toContainText("Scene");

      await page.locator('[data-testid="task28-doc-tab-logic-close"]').click();
      await expect(
        page.locator('[data-testid="task27-doc-tab-logic"]'),
      ).toBeHidden();
      await expect(
        page.locator('[data-testid="asset-unsaved-dialog"]'),
      ).toBeHidden();
      await expect(
        page.locator('[data-testid="code-unsaved-dialog"]'),
      ).toBeHidden();

      for (const key of ["Control+2", "Control+3", "Control+4"]) {
        await page.keyboard.press(key);
        await page.waitForTimeout(300);
        await expect(
          page.locator('[data-testid="task27-doc-tab-logic"]'),
        ).toBeHidden();
        await expect(
          page.locator('[data-testid="mode-context-bar-mode"]'),
        ).not.toContainText("Logic");
      }
    });

    test("close dirty asset tab: asks (Cancel keeps tab+edit), Save closes tab, lands scene, edit persisted", async ({
      page,
    }) => {
      const assetA = await createAsset(page, "Task28CloseA");
      await openAssetViaBrowser(page, assetA);
      await dirtyEditAsset(page, "CloseGuardedEdit");

      await page
        .locator('[data-testid="task28-doc-tab-asset-authoring-close"]')
        .click();
      await expectAssetDialog(page);
      await expect(
        page.locator('[data-testid="task27-doc-tab-asset-authoring"]'),
      ).toBeVisible();

      await page.locator('[data-testid="asset-unsaved-cancel-btn"]').click();
      await expect(
        page.locator('[data-testid="asset-unsaved-dialog"]'),
      ).toBeHidden();
      expect(await mode(page)).toBe("asset-authoring");
      expect((await assetLog(page)).size).toBeGreaterThan(0);

      await page
        .locator('[data-testid="task28-doc-tab-asset-authoring-close"]')
        .click();
      await expectAssetDialog(page);
      await page.locator('[data-testid="asset-unsaved-save-btn"]').click();
      await expect(
        page.locator('[data-testid="task27-doc-tab-asset-authoring"]'),
      ).toBeHidden({ timeout: 10_000 });
      await expect(
        page.locator('[data-testid="mode-context-bar-mode"]'),
      ).toContainText("Scene", { timeout: 10_000 });
      expect(await assetEntityNames(page, assetA)).toContain(
        "CloseGuardedEdit",
      );
    });

    test("code dirty guard: tab switch blocked, Cancel keeps edits, Discard drops them; dirty code close asks and Save persists", async ({
      page,
    }) => {
      await setMode(page, "code");
      await expect(page.locator('[data-testid="code-editor"]')).toBeVisible({
        timeout: 15_000,
      });
      // Create a source file via the real UI (empty state or New File).
      const createOne = page.getByRole("button", { name: "+ Create one" });
      if (await createOne.isVisible().catch(() => false)) {
        await createOne.click();
      } else {
        await page.getByRole("button", { name: "+ New File" }).click();
      }
      const codePromptInput = page.locator(
        '[data-testid="prompt-dialog-input"]',
      );
      await expect(codePromptInput).toBeVisible({ timeout: 10_000 });
      await expectActive(page, "prompt-dialog-input");
      await codePromptInput.fill("task28.rs");
      await expect(codePromptInput).toHaveValue("task28.rs");
      await page.locator('[data-testid="prompt-dialog-confirm-btn"]').click();
      await expect(page.locator(".cm-editor")).toBeVisible({ timeout: 15_000 });

      await page.locator(".cm-content").click();
      await page.keyboard.type("// task28 discarded edit");
      await expect(page.getByText(/• unsaved/)).toBeVisible({
        timeout: 10_000,
      });
      await expect(
        page.locator('[data-testid="task27-doc-tab-code-dirty"]'),
      ).toBeVisible();

      // Tab switch away from dirty code is blocked by the code guard.
      await page.locator('[data-testid="task27-doc-tab-scene"]').click();
      await expect(
        page.locator('[data-testid="code-unsaved-dialog"]'),
      ).toBeVisible({
        timeout: 10_000,
      });
      // TASK-118: modal focus contract on the code guard dialog.
      await expectModalFocusContract(
        page,
        "Unsaved Code Changes",
        "code-unsaved-cancel-btn",
      );
      expect(await mode(page)).toBe("code");

      await page.locator('[data-testid="code-unsaved-cancel-btn"]').click();
      await expect(
        page.locator('[data-testid="code-unsaved-dialog"]'),
      ).toBeHidden();
      expect(await mode(page)).toBe("code");
      await expect(page.getByText(/• unsaved/)).toBeVisible();

      // Discard drops the edit by explicit choice.
      await page.locator('[data-testid="task27-doc-tab-scene"]').click();
      await expect(
        page.locator('[data-testid="code-unsaved-dialog"]'),
      ).toBeVisible({
        timeout: 10_000,
      });
      await page.locator('[data-testid="code-unsaved-discard-btn"]').click();
      await expect(
        page.locator('[data-testid="mode-context-bar-mode"]'),
      ).toContainText("Scene", { timeout: 10_000 });

      // Dirty again, then close the code tab: asks, Save persists.
      // (Remount starts with no file open — select it from the list.)
      await page.locator('[data-testid="task27-doc-tab-code"]').click();
      await page.getByText("task28.rs").first().click();
      await expect(page.locator(".cm-editor")).toBeVisible({ timeout: 15_000 });
      await expect(page.locator(".cm-content")).not.toContainText(
        "task28 discarded edit",
      );
      await page.locator(".cm-content").click();
      await page.keyboard.type("// task28 saved edit");
      await expect(page.getByText(/• unsaved/)).toBeVisible({
        timeout: 10_000,
      });

      await page.locator('[data-testid="task28-doc-tab-code-close"]').click();
      await expect(
        page.locator('[data-testid="code-unsaved-dialog"]'),
      ).toBeVisible({
        timeout: 10_000,
      });
      await page.locator('[data-testid="code-unsaved-save-btn"]').click();
      await expect(
        page.locator('[data-testid="task27-doc-tab-code"]'),
      ).toBeHidden({
        timeout: 10_000,
      });
      await expect(
        page.locator('[data-testid="mode-context-bar-mode"]'),
      ).toContainText("Scene", { timeout: 10_000 });

      // Saved edit really persisted to the source store.
      await setMode(page, "code");
      await page.getByText("task28.rs").first().click();
      await expect(page.locator(".cm-editor")).toBeVisible({ timeout: 15_000 });
      await expect(page.locator(".cm-content")).toContainText(
        "task28 saved edit",
        {
          timeout: 10_000,
        },
      );
    });

    test("play is a mode, not a document: no play tab created, Stop returns to same document and selection", async ({
      page,
    }) => {
      await page.locator(`[data-testid="hierarchy-entity-${ENT_A}"]`).click();
      await expect(
        page.locator(`[data-testid="hierarchy-entity-${ENT_A}"].selected`),
      ).toBeVisible();

      // TASK-553: the single primary Play lives in the menubar.
      await page.locator('[data-testid="play-btn"]').click();
      await expect(
        page.locator('[data-testid="mode-context-bar-mode"]'),
      ).toContainText("Play", { timeout: 10_000 });
      await expect(
        page.locator('[data-testid="task27-doc-tab-play"]'),
      ).toBeHidden();
      await expect(
        page.locator('[data-testid="task27-doc-tab-world"]'),
      ).toBeHidden();
      await expect(
        page.locator('[data-testid="task27-doc-tab-scene"]'),
      ).toBeVisible();

      await page.locator('[data-testid="stop-btn"]').click();
      await expect(
        page.locator('[data-testid="mode-context-bar-mode"]'),
      ).toContainText("Scene", { timeout: 10_000 });
      await expect(
        page.locator(`[data-testid="hierarchy-entity-${ENT_A}"].selected`),
      ).toBeVisible();
    });

    test("play entered from a clean asset document: Stop returns to the asset document (not hardcoded scene)", async ({
      page,
    }) => {
      const assetA = await createAsset(page, "Task28PlayA");
      await openAssetViaBrowser(page, assetA);
      expect(await mode(page)).toBe("asset-authoring");

      await setMode(page, "play");
      await expect(
        page.locator('[data-testid="mode-context-bar-mode"]'),
      ).toContainText("Play", { timeout: 10_000 });
      await expect(
        page.locator('[data-testid="task27-doc-tab-play"]'),
      ).toBeHidden();

      await page.locator('[data-testid="stop-btn"]').click();
      await expect(
        page.locator('[data-testid="mode-context-bar-mode"]'),
      ).toContainText("Asset Authoring", { timeout: 10_000 });
      await expect(
        page.locator('[data-testid="authoring-asset-name"]'),
      ).toContainText(/task28playa/i);
    });
  },
);
