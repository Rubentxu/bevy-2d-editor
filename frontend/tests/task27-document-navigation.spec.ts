/**
 * TASK-27 — Spike: ActiveDocument (document tabs) vs global EditorMode.
 *
 * AC1 (characterization, measured on the pre-prototype app): real
 * journeys scene -> logic -> asset -> scene, plus play, with TWO
 * assets and unsaved changes. Pins what is preserved/lost today:
 * scene selection lives in the workspace controller (survives mode
 * switches), scene edits live in the backend log, logic graphs live
 * in the backend (editor remounts), asset edits live in a SINGLE
 * backend slot guarded only on the Back-to-Scene path.
 *
 * AC2 (prototype expectations, RED before the prototype): a document
 * tab bar (data-testid task27-doc-tabs) keeps scene/logic/asset/code
 * open simultaneously; activating another tab while the asset is
 * dirty is BLOCKED by the dirty guard (mode does not change) until
 * the user picks Save / Discard / Cancel; opening a SECOND asset
 * while the first is dirty goes through the same guard instead of
 * silently dropping the first asset's edits; Ctrl+1..4 switch tabs;
 * mode-aware undo routing follows the active tab.
 *
 * Falsation: the AC2 guard tests fail if the prototype loses unsaved
 * changes — pre-prototype they fail because no guard exists (second
 * asset opens over the dirty first one) and no tab bar exists.
 */
import { expect, Page, test } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { openMenu } from "./helpers/canonical-ui";

const WASM_LOAD_TIMEOUT = 120_000;
const ENT_A = "task27_ent_a";
const ENT_B = "task27_ent_b";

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
      typeof (window as any).__editorTest__.dispatch_command === "function",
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
        [a, "Task27 Alpha"],
        [b, "Task27 Beta"],
      ] as const) {
        await (w as any).__editorTest__.dispatch_command(
          JSON.stringify({
            command: {
              type: "CreateEntity",
              id,
              name,
              components: [
                { type_id: "editor.Name", values: { name } },
              ],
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

async function dirtyEditAsset(
  page: Page,
  entityName: string,
): Promise<void> {
  await page.evaluate(async (name) => {
    await (window as any).__editorTest__.dispatch_asset_command(
      JSON.stringify({
        type: "AddEntity",
        local_id: `e_${name}`,
        name,
        local_path: "/task27",
        components: [],
      }),
    );
  }, entityName);
  // useSceneAssets polls the log state every 500ms; give it a beat.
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
  await expect(page.locator('[data-testid="project-asset-browser"]')).toBeVisible({
    timeout: 10_000,
  });
  await page
    .locator(`[data-testid="asset-row-${assetId}"] [data-testid="asset-open-btn"]`)
    .click();
  await expect(page.locator('[data-testid="asset-authoring-view"]')).toBeVisible({
    timeout: 10_000,
  });
}

async function assetEntityNames(page: Page, assetId: string): Promise<string[]> {
  return page.evaluate(async (id) => {
    const w = window as any;
    await (w as any).__editorTest__.open_scene_asset(id);
    const doc = JSON.parse(await (w as any).__editorTest__.get_asset_document_json());
    return (doc.entities ?? []).map((e: any) => e.name);
  }, assetId);
}

async function selectEntity(page: Page, id: string): Promise<void> {
  await page.locator(`[data-testid="hierarchy-entity-${id}"]`).click();
  await expect(
    page.locator(`[data-testid="hierarchy-entity-${id}"].selected`),
  ).toBeVisible();
}

test.describe("TASK-27 AC1 — current navigation characterization", {
  tag: ["@domain"],
}, () => {
  test.beforeEach(async ({ page }) => {
    await bootstrap(page);
    await createSceneEntities(page);
  });

  test("scene -> logic (Tools menu) -> bridge back: selection + scene dirty preserved, logic graph persists in backend, editor remounts to picker", async ({
    page,
  }) => {
    await selectEntity(page, ENT_A);
    const sceneLogBefore = await page.evaluate(async () => {
      const raw = await (window as any).__editorTest__.get_log_state();
      return typeof raw === "string" ? JSON.parse(raw) : raw;
    });
    expect(sceneLogBefore.size).toBeGreaterThan(0);

    const toolsMenu = await openMenu(page, "tools");
    await toolsMenu.locator('[data-testid="menu-item-logic-editor"]').click();
    await expect(page.locator('[data-testid="mode-context-bar-mode"]')).toContainText(
      "Logic",
      { timeout: 10_000 },
    );
    await expect(page.locator('[data-testid="recipe-picker"]')).toBeVisible({
      timeout: 10_000,
    });
    await page.locator('[data-testid="recipe-blank-btn"]').click();
    await expect(
      page.locator('[data-testid="logic-graph-editor"]'),
    ).toBeVisible({ timeout: 15_000 });

    // No UI "back to scene" button exists in logic mode (the finding
    // this spike measures): the test bridge is the only direct path.
    await setMode(page, "scene");
    await expect(page.locator('[data-testid="mode-context-bar-mode"]')).toContainText(
      "Scene",
    );
    await expect(
      page.locator(`[data-testid="hierarchy-entity-${ENT_A}"].selected`),
    ).toBeVisible();
    const sceneLogAfter = await page.evaluate(async () => {
      const raw = await (window as any).__editorTest__.get_log_state();
      return typeof raw === "string" ? JSON.parse(raw) : raw;
    });
    expect(sceneLogAfter.size).toBe(sceneLogBefore.size);

    // Re-enter logic: backend graph survived the switch, but the
    // editor remounted and shows the recipe picker again (local
    // pickerDone state lost). Pin both facts.
    const toolsMenu2 = await openMenu(page, "tools");
    await toolsMenu2.locator('[data-testid="menu-item-logic-editor"]').click();
    await expect(page.locator('[data-testid="mode-context-bar-mode"]')).toContainText(
      "Logic",
      { timeout: 10_000 },
    );
    const graphJson: string = await page.evaluate(async () =>
      String(await (window as any).__editorTest__.get_logic_graph()),
    );
    expect(graphJson.length).toBeGreaterThan(10);
    await expect(page.locator('[data-testid="recipe-picker"]')).toBeVisible({
      timeout: 10_000,
    });
  });

  test("scene -> play -> scene via real buttons: selection preserved, shortcuts disabled in play", async ({
    page,
  }) => {
    await selectEntity(page, ENT_A);
    await page.locator(".menubar-play-button").click();
    await expect(page.locator('[data-testid="mode-context-bar-mode"]')).toContainText(
      "Play",
      { timeout: 10_000 },
    );
    // TASK-553: Stop is the menubar action (single primary Play).
    await page.locator('[data-testid="stop-btn"]').click();
    await expect(page.locator('[data-testid="mode-context-bar-mode"]')).toContainText(
      "Scene",
    );
    await expect(
      page.locator(`[data-testid="hierarchy-entity-${ENT_A}"].selected`),
    ).toBeVisible();
  });

  test("asset dirty guard on Back-to-Scene: dialog appears, Cancel preserves edit, Save&Leave persists it", async ({
    page,
  }) => {
    const assetA = await createAsset(page, "Task27AssetA");
    await openAssetViaBrowser(page, assetA);
    expect(await mode(page)).toBe("asset-authoring");
    await dirtyEditAsset(page, "Task27Victim");

    await page.locator('[data-testid="back-to-scene-btn"]').click();
    await expect(page.locator('[data-testid="asset-unsaved-dialog"]')).toBeVisible({
      timeout: 10_000,
    });
    await page.locator('[data-testid="asset-unsaved-cancel-btn"]').click();
    await expect(page.locator('[data-testid="asset-unsaved-dialog"]')).toBeHidden();
    expect(await mode(page)).toBe("asset-authoring");
    expect((await assetLog(page)).dirty ?? (await assetLog(page)).size > 0).toBeTruthy();

    await page.locator('[data-testid="back-to-scene-btn"]').click();
    await expect(page.locator('[data-testid="asset-unsaved-dialog"]')).toBeVisible({
      timeout: 10_000,
    });
    await page.locator('[data-testid="asset-unsaved-save-btn"]').click();
    await expect(page.locator('[data-testid="mode-context-bar-mode"]')).toContainText(
      "Scene",
      { timeout: 10_000 },
    );
    expect(await assetEntityNames(page, assetA)).toContain("Task27Victim");
  });
});

test.describe("TASK-27 AC2 — document tabs prototype", {
  tag: ["@domain"],
}, () => {
  test.beforeEach(async ({ page }) => {
    await bootstrap(page);
    await createSceneEntities(page);
  });

  test("tab bar appears after visiting logic+asset, activates modes, Ctrl+2/Ctrl+1 switch tabs", async ({
    page,
  }) => {
    await expect(page.locator('[data-testid="task27-doc-tabs"]')).toBeVisible({
      timeout: 10_000,
    });
    await expect(
      page.locator('[data-testid="task27-doc-tab-scene"]'),
    ).toBeVisible();

    const toolsMenu = await openMenu(page, "tools");
    await toolsMenu.locator('[data-testid="menu-item-logic-editor"]').click();
    await expect(page.locator('[data-testid="mode-context-bar-mode"]')).toContainText(
      "Logic",
      { timeout: 10_000 },
    );
    await expect(
      page.locator('[data-testid="task27-doc-tab-logic"]'),
    ).toBeVisible({ timeout: 10_000 });

    // Tab click back to scene (real UI path that did not exist).
    await page.locator('[data-testid="task27-doc-tab-scene"]').click();
    await expect(page.locator('[data-testid="mode-context-bar-mode"]')).toContainText(
      "Scene",
      { timeout: 10_000 },
    );

    // Keyboard tab switching.
    await page.keyboard.press("Control+2");
    await expect(page.locator('[data-testid="mode-context-bar-mode"]')).toContainText(
      "Logic",
      { timeout: 10_000 },
    );
    await page.keyboard.press("Control+1");
    await expect(page.locator('[data-testid="mode-context-bar-mode"]')).toContainText(
      "Scene",
      { timeout: 10_000 },
    );
  });

  test("dirty guard: tab switch away from dirty asset is blocked; Cancel keeps edit, Save&Leave persists it", async ({
    page,
  }) => {
    const assetA = await createAsset(page, "Task27GuardA");
    await openAssetViaBrowser(page, assetA);
    await dirtyEditAsset(page, "GuardedEdit");

    await page.locator('[data-testid="task27-doc-tab-scene"]').click();
    await expect(page.locator('[data-testid="asset-unsaved-dialog"]')).toBeVisible({
      timeout: 10_000,
    });
    // Blocked: still in asset-authoring, edit still dirty.
    expect(await mode(page)).toBe("asset-authoring");

    await page.locator('[data-testid="asset-unsaved-cancel-btn"]').click();
    await expect(page.locator('[data-testid="asset-unsaved-dialog"]')).toBeHidden();
    expect(await mode(page)).toBe("asset-authoring");
    const logAfterCancel = await assetLog(page);
    expect(logAfterCancel.size).toBeGreaterThan(0);

    // Second attempt, this time Save & Leave through the guard.
    await page.locator('[data-testid="task27-doc-tab-scene"]').click();
    await expect(page.locator('[data-testid="asset-unsaved-dialog"]')).toBeVisible({
      timeout: 10_000,
    });
    await page.locator('[data-testid="asset-unsaved-save-btn"]').click();
    await expect(page.locator('[data-testid="mode-context-bar-mode"]')).toContainText(
      "Scene",
      { timeout: 10_000 },
    );
    expect(await assetEntityNames(page, assetA)).toContain("GuardedEdit");
  });

  test("dirty guard: opening a SECOND asset while first is dirty is blocked; Discard&Open lands on second asset", async ({
    page,
  }) => {
    const assetA = await createAsset(page, "Task27First");
    const assetB = await createAsset(page, "Task27Second");
    await openAssetViaBrowser(page, assetA);
    await dirtyEditAsset(page, "FirstAssetEdit");

    await page
      .locator(`[data-testid="asset-row-${assetB}"] [data-testid="asset-open-btn"]`)
      .click();
    await expect(page.locator('[data-testid="asset-unsaved-dialog"]')).toBeVisible({
      timeout: 10_000,
    });
    // Still on the first asset: its name is the authoring header
    // (backend logical paths are lower-cased, so match loosely).
    await expect(page.locator('[data-testid="authoring-asset-name"]')).toContainText(
      /task27first/i,
    );

    await page.locator('[data-testid="asset-unsaved-discard-btn"]').click();
    await expect(page.locator('[data-testid="authoring-asset-name"]')).toContainText(
      /task27second/i,
      { timeout: 10_000 },
    );
    expect(await mode(page)).toBe("asset-authoring");
    // The discard was explicit: first asset's edit is gone by choice.
    expect(await assetEntityNames(page, assetA)).not.toContain("FirstAssetEdit");
  });

  test("shortcuts: undo routing follows the active tab (asset undo in asset tab, scene undo in scene tab)", async ({
    page,
  }) => {
    await selectEntity(page, ENT_A);
    const assetA = await createAsset(page, "Task27Undo");
    await openAssetViaBrowser(page, assetA);
    await dirtyEditAsset(page, "UndoMe");

    await page.locator("body").click({ position: { x: 5, y: 5 } });
    await page.keyboard.press("Control+z");
    // Poll the backend log: undo exhausted => can_undo false.
    await page.waitForFunction(
      async () => {
        const raw = await (window as any).__editorTest__.get_asset_log_state();
        const log = typeof raw === "string" ? JSON.parse(raw) : raw;
        return log.can_undo === false;
      },
      { timeout: 10_000 },
    );

    // Clean now: tab switch to scene is unguarded, Ctrl+Z hits scene.
    await page.locator('[data-testid="task27-doc-tab-scene"]').click();
    await expect(page.locator('[data-testid="mode-context-bar-mode"]')).toContainText(
      "Scene",
      { timeout: 10_000 },
    );
    // The scene tab button keeps focus (non-input), so the shortcut
    // bus sees Ctrl+Z directly. (Clicking the hierarchy header lands
    // on its search input, whose guard swallows the shortcut —
    // probe-verified; clicking the canvas may dispatch commands.)
    // Oracle = scene log cursor decrement. NOTE: the
    // snapshot/hierarchy keep showing ENT_B after keyboard undo —
    // get_scene_snapshot returns head state regardless of the log
    // cursor (probe-verified: cursor 1/2 with both entities present),
    // so entity visibility is NOT a valid undo oracle here.
    const sceneCursorBefore = await page.evaluate(async () => {
      const raw = await (window as any).__editorTest__.get_log_state();
      const log = typeof raw === "string" ? JSON.parse(raw) : raw;
      return log.cursor as number;
    });
    expect(sceneCursorBefore).toBeGreaterThanOrEqual(1);
    await page.keyboard.press("Control+z");
    await page.waitForFunction(
      async (before) => {
        const raw = await (window as any).__editorTest__.get_log_state();
        const log = typeof raw === "string" ? JSON.parse(raw) : raw;
        return log.cursor === before - 1;
      },
      sceneCursorBefore,
      { timeout: 10_000 },
    );
  });
});
