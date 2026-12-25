import { test, expect, type Page, type Locator } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task84-residual-visible-errors (TASK-84) — residual console-only
 * failures surface visibly, the ChangeWorkbench shows real op labels,
 * and the Validation Center includes the sprite diagnostics.
 *
 * Coverage (real UI paths; bridge seams declared inline where a
 * failure cannot be provoked through clicking alone, TASK-81 AC3 /
 * TASK-70 precedent):
 * 1. TilesetPanel load failure -> error toast (list_tilesets stubbed
 *    to reject before the panel mounts).
 * 2. SearchTab scene-asset open failure -> error toast (the
 *    `open_scene_asset` bridge export stubbed to reject; the search
 *    result itself is found through the real global search).
 * 3. JsonEditor invalid JSON on blur -> inline role=alert (real scene
 *    field seeded through load_scene_json, typed through the input).
 * 4. AddComponentButton schema-list failure -> toast + explained empty
 *    dropdown (list_schemas stubbed to reject); load_schema failure ->
 *    toast and NO editor opened, nothing saved (AC4; load_schema
 *    stubbed to reject, is_builtin_type stubbed sync-false so a
 *    non-builtin edit affordance exists).
 * 5. ValidationCenter (AC3): the three sprite diagnostic getters are
 *    stubbed with TASK-68-shaped payloads (the mapping under test is
 *    production code; the getters are the seam) and both ProblemsTab
 *    and the Validation Center must list all three codes with equal
 *    totals.
 * 6. ChangeWorkbench (AC2): a pending ChangeSet seeded through the
 *    real submit bridge must expand to real op labels from
 *    get_pending_change_set_ops, never bare "Op 1...N".
 *
 * Config: playwright.task84.config.ts (port 5269).
 */

const WASM_LOAD_TIMEOUT = 120_000;

function log84(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK84[${name}] ` + JSON.stringify(data));
}

async function bootToEditor(page: Page, bridgeFns: string[]): Promise<void> {
  for (let i = 0; i < 2; i++) {
    await page.goto("/?skip-welcome=1");
    await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
      timeout: WASM_LOAD_TIMEOUT,
    });
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  }
  await page.waitForFunction(
    (fns: string[]) =>
      fns.every((n) => typeof (window as any).__editorTest__?.[n] === "function"),
    bridgeFns,
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.waitForTimeout(1500);
}

/** First error toast whose text contains `text` (stack may hold several). */
function errorToast(page: Page, text: string): Locator {
  return page
    .locator('[data-testid="toast-error"]')
    .filter({ hasText: text })
    .first();
}

async function expectErrorToast(page: Page, text: string): Promise<void> {
  await expect(errorToast(page, text)).toBeVisible({ timeout: 15_000 });
}

const SCENE = {
  version: "1",
  scene_id: "task84-scene",
  name: "Task84 Scene",
  entities: [
    {
      id: "e1",
      name: "Alpha",
      components: [{ type_id: "editor.Name", values: { name: "Alpha" } }],
    },
    {
      id: "e2",
      name: "Beta",
      components: [{ type_id: "editor.Name", values: { name: "Beta" } }],
    },
    {
      id: "e3",
      name: "Payload",
      components: [
        { type_id: "editor.Name", values: { name: "Payload" } },
        { type_id: "test.Payload", values: { payload: { nested: 1 } } },
      ],
    },
  ],
};

async function loadScene(page: Page): Promise<void> {
  await page.evaluate(
    (scene) => (window as any).__editorTest__.load_scene_json(JSON.stringify(scene)),
    SCENE,
  );
  await page.waitForTimeout(500);
}

async function selectEntity(page: Page, id: string): Promise<void> {
  await page.evaluate(
    (eid) => (window as any).__setSelectedEntityId?.(eid),
    id,
  );
}

test.describe("TASK-84 residual visible errors", () => {
  test("tileset/search/json-editor/add-component failures are visible; failed load_schema opens no editor", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    await bootToEditor(page, [
      "load_scene_json",
      "list_schemas",
      "load_schema",
      "save_schema",
      "is_builtin_type",
      "list_tilesets",
      "create_scene_asset",
      "open_scene_asset",
      "get_scene_snapshot",
    ]);
    await loadScene(page);

    // 1) TilesetPanel: list_tilesets rejection -> visible toast.
    await page.evaluate(() => {
      const w = window as any;
      w.__t84OrigListTilesets = (w as any).__editorTest__.list_tilesets;
      (w as any).__editorTest__.list_tilesets = async () => {
        throw new Error("TASK84 stub: list_tilesets unavailable");
      };
    });
    await page.evaluate(() =>
      (window as any).__executeCommand?.("view.toggle-tileset"),
    );
    await expectErrorToast(page, "Failed to load tilesets");
    await expect(errorToast(page, "Failed to load tilesets")).toContainText(
      "TASK84 stub: list_tilesets unavailable",
    );
    log84("tileset-load-toast-ok", {});
    await page.evaluate(() => {
      const w = window as any;
      (w as any).__editorTest__.list_tilesets = w.__t84OrigListTilesets;
    });
    await page.evaluate(() =>
      (window as any).__executeCommand?.("view.toggle-tileset"),
    );

    // 2) SearchTab: scene-asset open rejection -> visible toast. Seam:
    // the `open_scene_asset` bridge export stubbed to reject (the app
    // reinstalls its __openSceneAssetFromSearch hook on mode switches,
    // so the deeper bridge export is the stable seam for this path).
    await page.evaluate(async () => {
      const w = window as any;
      await (w as any).__editorTest__.create_scene_asset("t84searchasset", "actor");
      w.__t84OrigOpenSceneAsset = (w as any).__editorTest__.open_scene_asset;
      w.__t84OpenSceneAssetCalls = 0;
      (w as any).__editorTest__.open_scene_asset = async () => {
        w.__t84OpenSceneAssetCalls += 1;
        throw new Error("TASK84 stub: open_scene_asset unavailable");
      };
    });
    await page.getByTestId("bottom-dock-tab-search").click();
    await page.getByTestId("global-search-input").fill("t84searchasset");
    const searchResult = page.locator(
      '[data-testid^="global-search-result-scene-asset-"]',
    );
    await expect(searchResult.first()).toBeVisible({ timeout: 60_000 });
    await searchResult.first().click();
    await expect
      .poll(
        () =>
          page.evaluate(() => (window as any).__t84OpenSceneAssetCalls ?? 0),
        { timeout: 15_000 },
      )
      .toBeGreaterThanOrEqual(1);
    await expectErrorToast(page, "Could not open asset");
    await expect(errorToast(page, "Could not open asset")).toContainText(
      "TASK84 stub: open_scene_asset unavailable",
    );
    log84("search-open-toast-ok", {});
    await page.evaluate(() => {
      const w = window as any;
      (w as any).__editorTest__.open_scene_asset = w.__t84OrigOpenSceneAsset;
    });

    // 3) JsonEditor: invalid JSON on blur -> inline role=alert, no commit.
    // The search click switched to asset-authoring mode first; return
    // to scene mode so the entity Inspector (and its fields) render.
    await page.evaluate(() => (window as any).__setEditorMode?.("scene"));
    await page.waitForTimeout(500);
    await selectEntity(page, "e3");
    const jsonInput = page.getByTestId("field-payload-json-input");
    await expect(jsonInput).toBeVisible({ timeout: 30_000 });
    await jsonInput.fill("{invalid json");
    await page.keyboard.press("Tab");
    const jsonError = page.getByTestId("field-payload-json-error");
    await expect(jsonError).toBeVisible({ timeout: 15_000 });
    await expect(jsonError).toContainText("Invalid JSON");
    log84("json-editor-alert-ok", { text: await jsonError.textContent() });

    // 4a) AddComponentButton: list_schemas rejection -> toast + explained
    // empty dropdown (not a bare "No schemas available").
    await page.evaluate(() => {
      const w = window as any;
      w.__t84OrigListSchemas = (w as any).__editorTest__.list_schemas;
      (w as any).__editorTest__.list_schemas = async () => {
        throw new Error("TASK84 stub: list_schemas unavailable");
      };
    });
    await selectEntity(page, "e1");
    await expect(page.getByTestId("add-component-btn-e1")).toBeVisible({
      timeout: 30_000,
    });
    await expectErrorToast(page, "Could not load schemas");
    await page.getByTestId("add-component-btn-e1").click();
    const schemasError = page.getByTestId("add-component-schemas-error-e1");
    await expect(schemasError).toBeVisible({ timeout: 15_000 });
    await expect(schemasError).toContainText(
      "TASK84 stub: list_schemas unavailable",
    );
    log84("add-component-list-error-ok", {});
    await page.evaluate(() => {
      const w = window as any;
      (w as any).__editorTest__.list_schemas = w.__t84OrigListSchemas;
    });
    await page.keyboard.press("Escape");

    // 4b) AC4: load_schema rejection -> toast, editor never opens, the
    // save bridge is never called (no invented empty schema can land).
    await page.evaluate(() => {
      const w = window as any;
      w.__t84OrigLoadSchema = (w as any).__editorTest__.load_schema;
      w.__t84OrigIsBuiltin = (w as any).__editorTest__.is_builtin_type;
      w.__t84OrigSaveSchema = (w as any).__editorTest__.save_schema;
      w.__t84SaveSchemaCalls = 0;
      (w as any).__editorTest__.is_builtin_type = () => false;
      (w as any).__editorTest__.load_schema = async () => {
        throw new Error("TASK84 stub: load_schema unavailable");
      };
      (w as any).__editorTest__.save_schema = async (...args: unknown[]) => {
        w.__t84SaveSchemaCalls += 1;
        return w.__t84OrigSaveSchema(...args);
      };
    });
    await selectEntity(page, "e2");
    await page.getByTestId("add-component-btn-e2").click();
    const editBtn = page
      .locator('[data-testid="add-component-dropdown-e2"] .edit-icon')
      .first();
    await expect(editBtn).toBeVisible({ timeout: 30_000 });
    await editBtn.click();
    await expectErrorToast(page, "Could not open schema");
    await expect(errorToast(page, "Could not open schema")).toContainText(
      "TASK84 stub: load_schema unavailable",
    );
    await expect(page.getByTestId("schema-kind-toggle")).toHaveCount(0);
    const saveCalls = await page.evaluate(
      () => (window as any).__t84SaveSchemaCalls,
    );
    expect(saveCalls, "save_schema must not be called").toBe(0);
    log84("load-schema-no-editor-ok", { saveCalls });
    await page.evaluate(() => {
      const w = window as any;
      (w as any).__editorTest__.load_schema = w.__t84OrigLoadSchema;
      (w as any).__editorTest__.is_builtin_type = w.__t84OrigIsBuiltin;
      (w as any).__editorTest__.save_schema = w.__t84OrigSaveSchema;
    });
  });

  test("ValidationCenter includes sprite/material/texture diagnostics with ProblemsTab-matching total", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    await bootToEditor(page, [
      "load_scene_json",
      "get_sprite_image_diagnostics",
      "get_sprite_material_diagnostics",
      "get_texture_profile_diagnostics",
      "get_validation_issues_wasm",
      "get_scene_snapshot",
    ]);
    await loadScene(page);

    // Seam (declared): the three diagnostic getters return TASK-68-shaped
    // payloads; the production mapping in validation-center.ts and the
    // Validation Center UI are what is under test.
    await page.evaluate(() => {
      const w = window as any;
      (w as any).__editorTest__.get_sprite_image_diagnostics = () =>
        JSON.stringify([
          { asset: "t84-ghost.png", error: "file missing (stubbed)" },
        ]);
      (w as any).__editorTest__.get_sprite_material_diagnostics = () =>
        JSON.stringify([
          {
            entity: "entity e1",
            preset: "Flash",
            error: "preset not registered (stubbed)",
          },
        ]);
      (w as any).__editorTest__.get_texture_profile_diagnostics = () =>
        JSON.stringify([
          {
            asset: "t84-hero.png",
            profile: "Nearest",
            reason: "derived_missing",
            applied: false,
          },
        ]);
    });

    await page.getByTestId("bottom-dock-tab-problems").click();
    const problems = page.locator('[data-testid="bottom-tabpanel-problems"]');
    await expect(problems.getByText("sprite_image_not_found")).toBeVisible({
      timeout: 60_000,
    });
    await expect(problems.getByText("sprite_material_not_applied")).toBeVisible(
      { timeout: 60_000 },
    );
    await expect(
      problems.getByText("texture_profile_derived_missing"),
    ).toBeVisible({ timeout: 60_000 });
    // Let one more 5s sprite poll settle before counting either surface.
    await page.waitForTimeout(5_500);
    const problemsCount = await page
      .locator('[data-testid="bottom-tabpanel-problems"] li')
      .count();
    log84("problems-count", { problemsCount });
    expect(problemsCount).toBeGreaterThanOrEqual(3);

    await page.evaluate(() =>
      (window as any).__executeCommand?.("view.toggle-validation"),
    );
    const vc = page.getByTestId("validation-center");
    await expect(vc).toBeVisible({ timeout: 30_000 });
    await expect(vc.getByText("sprite_image_not_found").first()).toBeVisible({
      timeout: 60_000,
    });
    await expect(
      vc.getByText("sprite_material_not_applied").first(),
    ).toBeVisible({
      timeout: 60_000,
    });
    await expect(
      vc.getByText("texture_profile_derived_missing").first(),
    ).toBeVisible({
      timeout: 60_000,
    });
    const vcTotal = Number(
      (await page.getByTestId("vc-total-badge").textContent()) ?? "0",
    );
    log84("validation-center-count", { vcTotal, problemsCount });
    expect(vcTotal, "ValidationCenter total must match ProblemsTab").toBe(
      problemsCount,
    );
  });

  test("workbench expands to real op labels from get_pending_change_set_ops", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    await bootToEditor(page, [
      "load_scene_json",
      "submit_pending_change_set",
      "get_pending_change_sets",
      "get_pending_change_set_ops",
    ]);
    await loadScene(page);

    const changeId = `t84labels-${Date.now()}`;
    const submitted = await page.evaluate(
      ([id, ops]) =>
        (window as any).__editorTest__.submit_pending_change_set(
          JSON.stringify({
            id,
            origin: "Human",
            actor: "user",
            rationale: "TASK-84 workbench labels",
            ops,
            submitted_at_ms: Date.now(),
          }),
        ),
      [
        changeId,
        [
          {
            type: "CreateEntity",
            id: "e3",
            name: "CreatedEntity",
            components: [
              { type_id: "editor.Name", values: { name: "CreatedEntity" } },
            ],
          },
          {
            type: "RenameEntity",
            entity_id: "e1",
            new_name: "RenamedE1",
          },
        ],
      ] as const,
    );
    expect(submitted, "change set submitted").toBeTruthy();

    await page.getByTestId("bottom-dock-tab-workbench").click();
    const card = page.locator(`[data-change-set-id="${changeId}"]`);
    await expect(card).toBeVisible({ timeout: 60_000 });

    const header = card.locator(".cw-card-header");
    if ((await header.getAttribute("aria-expanded")) !== "true") {
      await header.click();
    }
    await expect(card.getByText(/CreateEntity/).first()).toBeVisible({
      timeout: 60_000,
    });
    await expect(card.getByText(/RenameEntity/).first()).toBeVisible({
      timeout: 60_000,
    });
    const labels = await card.locator(".cw-op-label").allTextContents();
    log84("workbench-labels", { changeId, labels });
    expect(labels.some((l) => l.includes("CreateEntity"))).toBe(true);
    expect(labels.some((l) => l.includes("CreatedEntity"))).toBe(true);
    expect(labels.some((l) => l.includes("RenameEntity"))).toBe(true);
    expect(labels.some((l) => l.includes("RenamedE1"))).toBe(true);
    expect(labels).not.toContain("Op 1");
    expect(labels).not.toContain("Op 2");
  });
});
