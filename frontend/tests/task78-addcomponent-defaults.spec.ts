import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import {
  snapshot,
  dismissOnboardingIfVisible,
  saveSceneViaUi,
  loadProjectViaUi,
} from "./helpers/canonical-ui";

/**
 * task78-addcomponent-defaults (TASK-78) — the pure-GUI add-component
 * journey that used to render an empty card:
 *
 * AC1  Create an entity through the GUI — since TASK-358 creation
 *      already carries editor.Sprite2D (template with the same
 *      backend-materialized defaults the GUI dropdown add produces),
 *      the sprite-asset-picker is there immediately, and assigning
 *      an imported PNG works end to end (snapshot value, thumbnail,
 *      save + reload persistence). The GUI dropdown add itself is
 *      still proven by AC2's custom schema below and by AC3.
 * AC2  A custom schema created through the Schema Authoring panel
 *      (game.Task78Health, F32 hp default 100) added through the GUI
 *      shows its fields with the schema defaults and accepts edits
 *      that persist.
 * AC3  The same GUI add works in asset-authoring mode. Note: that
 *      surface has no add-entity control (pre-existing gap), so the
 *      test sets up an EMPTY entity (zero components) in an opened
 *      asset through the bridge; the component itself is added,
 *      filled and edited only through real controls.
 * AC4  A Sprite2D without an image shows the legible no-image line
 *      in its card (`sprite-no-image`) until an image is assigned.
 *
 * Nothing is seeded via scene JSON: entities, components, schema and
 * image all enter through real controls.
 *
 * Config: playwright.task78.config.ts (port 5262).
 */

const WASM_LOAD_TIMEOUT = 120_000;
const HERO_NAME = "t78-hero.png";
const ASSET_NAME = "t78-asset.png";
const CUSTOM_TYPE = "game.Task78Health";
// Same 1x1 PNG fixture as asset-thumbnails.spec.ts.
const TINY_PNG_BASE64 =
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8/5+hHgAHggJ/PchI7wAAAABJRU5ErkJggg==";

const T0 = Date.now();
function log78(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(
    `TASK78[${((Date.now() - T0) / 1000).toFixed(1)}s:${name}] ` +
      JSON.stringify(data),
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

async function selectEntityRow(page: Page, entityId: string): Promise<void> {
  const row = page.locator(`[data-testid="hierarchy-entity-${entityId}"]`);
  await expect(row).toBeVisible({ timeout: 30_000 });
  try {
    await row.click({ timeout: 30_000 });
  } catch {
    log78("hierarchy-force-click", { entityId });
    await row.click({ timeout: 30_000, force: true });
  }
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
 * dialog stays open: a re-render can reset the controlled input
 * between fill and click, which would submit an empty/wrong value.
 * Exits as soon as the dialog closes, i.e. once the submit observably
 * took effect (the caller then asserts the resulting state).
 */
async function submitPromptStep(
  page: Page,
  title: string,
  value: string,
): Promise<void> {
  await expectActive(page, "prompt-dialog-input");
  const input = page.locator('[data-testid="prompt-dialog-input"]');
  const confirm = page.locator('[data-testid="prompt-dialog-confirm-btn"]');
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
        await input.fill(value);
        if ((await input.inputValue().catch(() => "")) !== value) return false;
        await confirm.click({ timeout: 2_000 }).catch(() => undefined);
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

/** Snapshot component values for one entity/type (read-only probe). */
async function componentValues(
  page: Page,
  entityId: string,
  typeId: string,
): Promise<Record<string, any>> {
  const snap = await snapshot(page);
  const ent = (snap.entities as any[]).find((e) => e.id === entityId);
  const comp = (ent?.components ?? []).find((c: any) => c.type_id === typeId);
  return comp?.values ?? {};
}

test.describe("TASK-78 AddComponent materializes schema defaults", () => {
  test("AC1+AC2+AC4 GUI entity -> Sprite2D picker + PNG assign + custom schema defaults, persisted", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await boot(page);

    // 0) Named scene + entity, both through real controls (task74 pattern).
    await page.locator('[data-testid="scene-tab-new-btn"]').click();
    await submitPromptStep(page, "New Scene", "Task78 Main");
    await expect(
      page.locator('[data-testid="scene-tab-Task78 Main"]'),
    ).toBeVisible({ timeout: 10_000 });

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
    const entityId = (await snapshot(page)).entities[0].id;
    log78("entity-created", { entityId });
    await selectEntityRow(page, entityId);

    // 1) Import the PNG through the AssetNavigator entry point (task65).
    const importBtn = page.locator('[data-testid="import-image-btn"]').first();
    if (!(await importBtn.isVisible().catch(() => false))) {
      const strip = page.getByRole("button", { name: "Open Assets dock" });
      if (await strip.isVisible().catch(() => false)) await strip.click();
    }
    await expect(importBtn).toBeVisible({ timeout: 15_000 });
    await page
      .locator('[data-testid="import-image-input"]')
      .first()
      .setInputFiles({
        name: HERO_NAME,
        mimeType: "image/png",
        buffer: Buffer.from(TINY_PNG_BASE64, "base64"),
      });
    const status = page.locator('[data-testid="import-image-status"]').first();
    await expect(status).toBeVisible({ timeout: 15_000 });
    await expect(status).toContainText(HERO_NAME);
    log78("png-imported", { name: HERO_NAME });

    // 2) AC1 (TASK-358): editor.Sprite2D arrives with the creation
    //    template, materialized by the same backend defaults path as
    //    a GUI dropdown add. The card must show the picker plus
    //    color/anchor rows, and AC4's no-image line — with no
    //    dropdown steps. (entityId scopes nothing here: the card is
    //    the selected entity's, asserted via the picker below.)

    const picker = page.locator('[data-testid="sprite-asset-picker"]');
    await expect(picker).toBeVisible({ timeout: 30_000 });
    await expect(page.locator('[data-testid="field-row-color"]')).toBeVisible();
    await expect(
      page.locator('[data-testid="field-row-anchor"]'),
    ).toBeVisible();
    const noImage = page.locator('[data-testid="sprite-no-image"]');
    await expect(noImage).toBeVisible({ timeout: 10_000 });
    await expect(noImage).toContainText("No image assigned");

    await expect
      .poll(async () => componentValues(page, entityId, "editor.Sprite2D"), {
        timeout: 15_000,
        message: "Sprite2D schema defaults materialized on add",
      })
      .toMatchObject({
        asset: "",
        color: { r: 1, g: 1, b: 1, a: 1 },
        anchor: "Center",
      });
    log78("sprite-defaults", {
      values: await componentValues(page, entityId, "editor.Sprite2D"),
    });

    // 3) Assign the imported PNG with the picker; edit anchor too.
    await picker.selectOption(HERO_NAME);
    await expect
      .poll(
        async () =>
          (await componentValues(page, entityId, "editor.Sprite2D")).asset,
        { timeout: 15_000, message: "picker commits Sprite2D.asset" },
      )
      .toBe(HERO_NAME);
    await expect(page.locator('[data-testid="sprite-no-image"]')).toHaveCount(
      0,
    );
    await expect(
      page.locator('[data-testid="sprite-asset-thumbnail"]'),
    ).toBeVisible({ timeout: 10_000 });

    await page
      .locator('[data-testid="field-anchor-select"]')
      .selectOption("TopLeft");
    await expect
      .poll(
        async () =>
          (await componentValues(page, entityId, "editor.Sprite2D")).anchor,
        { timeout: 15_000, message: "anchor edit commits" },
      )
      .toBe("TopLeft");
    log78("sprite-assigned", {
      values: await componentValues(page, entityId, "editor.Sprite2D"),
    });

    // 4) AC2: custom schema through the Schema Authoring panel
    //    (schema-authoring.spec.ts helpers), then GUI add + edit.
    const aiSection = page.locator(
      '[data-testid="inspector-section-ai-actions"]',
    );
    if (await aiSection.count()) {
      const header = aiSection.locator(".inspector-section-header");
      if ((await header.getAttribute("aria-expanded")) !== "true") {
        await header.click();
      }
    }
    await page.locator(".new-schema-btn").click();
    await expect(page.locator(".schema-authoring-panel")).toBeVisible({
      timeout: 10_000,
    });
    await page.fill('input[placeholder="game.MyComponent"]', CUSTOM_TYPE);
    await expect(
      page.locator('input[placeholder="game.MyComponent"]'),
    ).toHaveValue(CUSTOM_TYPE);
    await page.fill('input[placeholder="My Component"]', "Task78 Health");
    await expect(page.locator('input[placeholder="My Component"]')).toHaveValue(
      "Task78 Health",
    );
    await page.click(".add-field-btn");
    const fieldRow = page.locator(".schema-field-row").last();
    await fieldRow.locator(".schema-field-name").fill("hp");
    await expect(fieldRow.locator(".schema-field-name")).toHaveValue("hp");
    await fieldRow.locator(".schema-field-name").blur();
    await fieldRow.locator(".schema-field-type").selectOption("F32");
    await expect(fieldRow.locator(".schema-field-type")).toHaveValue("F32");
    await fieldRow.locator('input[type="number"]').first().fill("100");
    await expect(fieldRow.locator('input[type="number"]').first()).toHaveValue(
      "100",
    );
    await fieldRow.locator('input[type="number"]').first().blur();
    await page.click(".save-btn");
    await expect(page.locator(".schema-authoring-panel")).not.toBeVisible({
      timeout: 10_000,
    });
    log78("custom-schema-saved", { typeId: CUSTOM_TYPE });

    await selectEntityRow(page, entityId);
    await page.locator(`[data-testid="add-component-btn-${entityId}"]`).click();
    await page.locator(`[data-testid="add-schema-${CUSTOM_TYPE}"]`).click();

    await expect(page.locator('[data-testid="field-hp"]')).toBeVisible({
      timeout: 15_000,
    });
    await expect
      .poll(async () => componentValues(page, entityId, CUSTOM_TYPE), {
        timeout: 15_000,
        message: "custom schema default hp=100 materialized",
      })
      .toMatchObject({ hp: 100 });
    log78("custom-defaults", {
      values: await componentValues(page, entityId, CUSTOM_TYPE),
    });

    const hpInput = page.locator('[data-testid="field-hp"] input');
    await hpInput.fill("42");
    await expect(hpInput).toHaveValue("42");
    await hpInput.press("Tab");
    await expect
      .poll(async () => componentValues(page, entityId, CUSTOM_TYPE), {
        timeout: 15_000,
        message: "hp edit commits",
      })
      .toMatchObject({ hp: 42 });

    // 5) Save through the File menu, reload, Load Project: sprite
    //    asset, anchor and custom hp survive.
    await saveSceneViaUi(page, "Task78 Main");
    await page.reload();
    await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
      timeout: WASM_LOAD_TIMEOUT,
    });
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    await loadProjectViaUi(page);
    await selectEntityRow(page, entityId);

    await expect(
      page.locator('[data-testid="sprite-asset-picker"]'),
    ).toBeVisible({ timeout: 30_000 });
    await expect(
      page.locator('[data-testid="sprite-asset-picker"]'),
    ).toHaveValue(HERO_NAME);
    const spriteAfter = await componentValues(
      page,
      entityId,
      "editor.Sprite2D",
    );
    expect(spriteAfter.asset).toBe(HERO_NAME);
    expect(spriteAfter.anchor).toBe("TopLeft");
    const customAfter = await componentValues(page, entityId, CUSTOM_TYPE);
    expect(customAfter.hp).toBe(42);
    log78("persisted", { sprite: spriteAfter, custom: customAfter });

    expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);
    log78("done", {});
  });

  test("AC3 GUI add in asset-authoring materializes defaults and accepts a PNG", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await boot(page);
    await page.waitForFunction(
      () =>
        typeof (window as any).__editorTest__.create_scene_asset === "function" &&
        typeof (window as any).__editorTest__.open_scene_asset === "function" &&
        typeof (window as any).__editorTest__.dispatch_asset_command === "function" &&
        typeof (window as any).__editorTest__.get_asset_document_json === "function",
      undefined,
      { timeout: WASM_LOAD_TIMEOUT },
    );

    // Setup only: create + open an asset and add an EMPTY entity
    // (zero components — nothing is seeded with values).
    const assetId = await page.evaluate(async () => {
      const raw = await (window as any).__editorTest__.create_scene_asset(
        "task78-actor",
        "actor",
      );
      const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
      return parsed?.asset_id ?? null;
    });
    expect(assetId, "scene asset created").toBeTruthy();
    await page.evaluate(
      (id) => (window as any).__editorTest__.open_scene_asset(id),
      assetId as string,
    );
    await page.evaluate(() => {
      // The bridge parses the bare AssetCommand (tagged by `type`).
      (window as any).__editorTest__.dispatch_asset_command(
        JSON.stringify({
          type: "AddEntity",
          local_id: "root",
          name: "T78Root",
          local_path: "/t78-root",
          components: [],
        }),
      );
    });

    // Persist the setup entity: reopening reloads the OPFS body, and
    // the dirty guard would defer the GUI open behind the unsaved
    // dialog while the setup dispatch is un-saved.
    await page.evaluate(async () => {
      await (window as any).__editorTest__.save_scene_asset();
    });

    // Open the asset through the real Project Asset Browser (the
    // frontend document state only loads on that path), then drive
    // the authoring controls.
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
    const row = page.locator(
      `[data-testid="asset-row-${assetId}"] [data-testid="asset-open-btn"]`,
    );
    await expect(row).toBeVisible({ timeout: 15_000 });
    await row.click();
    await expect(
      page.locator('[data-testid="asset-authoring-view"]'),
    ).toBeVisible({ timeout: 30_000 });

    const assetSpriteValues = async (): Promise<Record<string, any>> => {
      const raw = await page.evaluate(() =>
        (window as any).__editorTest__.get_asset_document_json(),
      );
      const doc = typeof raw === "string" ? JSON.parse(raw) : raw;
      const ent = (doc?.entities ?? []).find((e: any) => e.local_id === "root");
      const comp = (ent?.components ?? []).find(
        (c: any) => c.type_id === "editor.Sprite2D",
      );
      return comp?.values ?? {};
    };

    await page.locator('[data-testid="entity-item-root"]').click();
    await expect(page.locator('[data-testid="entity-editor"]')).toBeVisible({
      timeout: 15_000,
    });

    await page.locator('[data-testid="add-component-btn-root"]').click();
    await page.locator('[data-testid="add-schema-editor.Sprite2D"]').click();

    await expect(
      page.locator('[data-testid="sprite-asset-picker"]'),
    ).toBeVisible({ timeout: 30_000 });
    await expect(page.locator('[data-testid="sprite-no-image"]')).toBeVisible({
      timeout: 10_000,
    });
    await expect
      .poll(assetSpriteValues, {
        timeout: 15_000,
        message: "asset Sprite2D schema defaults materialized",
      })
      .toMatchObject({
        asset: "",
        color: { r: 1, g: 1, b: 1, a: 1 },
        anchor: "Center",
      });
    log78("asset-sprite-defaults", { values: await assetSpriteValues() });

    // Import a PNG from the card's own import control (imports and
    // assigns in asset mode) and verify the committed value.
    await page
      .locator('[data-testid="sprite-asset-import-input"]')
      .setInputFiles({
        name: ASSET_NAME,
        mimeType: "image/png",
        buffer: Buffer.from(TINY_PNG_BASE64, "base64"),
      });
    await expect
      .poll(async () => (await assetSpriteValues()).asset, {
        timeout: 15_000,
        message: "asset sprite import assigns the image",
      })
      .toBe(ASSET_NAME);
    await expect(
      page.locator('[data-testid="sprite-asset-picker"]'),
    ).toHaveValue(ASSET_NAME);
    log78("asset-sprite-assigned", { values: await assetSpriteValues() });

    await page.locator('[data-testid="asset-save-btn"]').click();
    await page.waitForTimeout(800);
    expect((await assetSpriteValues()).asset).toBe(ASSET_NAME);

    expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);
    log78("asset-done", {});
  });
});
