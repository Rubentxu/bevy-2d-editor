import { test, expect, type Page, type Locator } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task117-autointgrid-layers (TASK-117) — Auto and IntGrid layers are
 * creatable from the GUI: create, see in Layers, persist.
 *
 * Before the fix (TASK-98 residual limitation): the document model
 * and the list API already carried Auto/IntGrid layers (Rust-tested),
 * but TASK-96's GUI creation form only created tile layers, so
 * Auto/IntGrid had no user journey and no E2E evidence. The fix adds
 * a kind selector (tile / auto / int_grid) to the same TilesetPanel
 * creation form, reusing the TASK-96 document-mutation route (build
 * updated document JSON → set_asset_document → save). An auto layer
 * additionally requires a source tile layer (Rust
 * `AutoLayer.source_layer_id`), so the journey creates the tile
 * layer first and then the auto layer sourced from it.
 *
 * This spec drives the REAL journey only, by UI clicks/fills:
 *  1. Enter asset-authoring through the Tools menu and toggle the
 *     Tileset Panel on (task96/task98 pattern).
 *  2. Create a tileset through the panel form, create a level scene
 *     asset through the ProjectAssetBrowser dialogs, open it.
 *  3. Create a tile layer (TASK-96 regression: kind default), then
 *     an auto layer (kind=auto, tileset + the tile layer as source),
 *     then an IntGrid layer (kind=int_grid, no tileset control).
 *     Each must appear in the panel layers list with its kind (AC1).
 *  4. Reload + Load Project + reopen by GUI (the authoring document
 *     prop only refreshes across a reload — task98 finding): the
 *     Layers tab count is 3 and the auto/int_grid rows show name,
 *     type and real counts with honest read-only detail (source
 *     layer and tileset for auto; no inert Delete) (AC1 persist).
 *  5. Read-only bridge cross-check: document layers and the list
 *     API agree on kinds, the auto source/tileset ids, and the
 *     int_grid row (task96/task98 pattern).
 *
 * No asset or layer is seeded through the bridge: every mutation
 * goes through a visible control.
 *
 * Config: playwright.task117.config.ts (port 5292).
 */

const WASM_LOAD_TIMEOUT = 120_000;
const IMAGE_REF = "assets/tilesets/grass.png";
const TILESET_NAME = "t117-grass";
const LEVEL_NAME = "t117-level";
const TILE_LAYER_NAME = "Ground-t117";
const AUTO_LAYER_NAME = "Auto-t117";
const INTGRID_LAYER_NAME = "Collision-t117";

function log117(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK117[${name}] ` + JSON.stringify(data));
}

async function boot(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.waitForFunction(
    () =>
      typeof (window as any).__editorTest__.list_tilesets === "function" &&
      typeof (window as any).__editorTest__.create_scene_asset === "function" &&
      typeof (window as any).__editorTest__.get_asset_document_json === "function" &&
      typeof (window as any).__editorTest__.list_scene_instance_layers_wasm === "function",
    undefined,
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.waitForTimeout(1000);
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
      // 60s (TASK-121 local-authority calibration): the create submit
      // round-trip through the dev WASM exceeded 30s under cohort load
      // (task96/task98 timeouts; both pass isolated). The predicate
      // still requires real dialog closure — no assertion weakened.
      { timeout: 60_000 },
    )
    .toBe(true);
}

/** Open a top-level menu by its trigger and return the dropdown. */
async function openMenu(page: Page, label: string): Promise<Locator> {
  const trigger = page.locator(
    `[data-testid="menu-${label.toLowerCase()}"] .menu-trigger`,
  );
  await expect(trigger).toBeVisible({ timeout: 30_000 });
  // Scope by menu label: another menu's dropdown may still be
  // visible; accepting any dropdown would return the wrong menu.
  const dropdown = page.locator(
    `[data-testid="menu-dropdown"][aria-label="${label} menu"]`,
  );
  // Ensure-open: the trigger is a toggle and hovering it schedules
  // an open after 200ms (MenuDropdown); a blind click can land
  // after that timer and toggle the menu closed on slow runners.
  // Click only while no dropdown is visible.
  await expect
    .poll(
      async () => {
        if (await dropdown.isVisible()) return true;
        await trigger.click({ timeout: 5_000 }).catch(() => undefined);
        return dropdown.isVisible();
      },
      { timeout: 30_000 },
    )
    .toBe(true);
  return dropdown;
}

/** Enter asset-authoring through the real Tools menu route. */
async function enterAuthoring(page: Page): Promise<void> {
  const dropdown = await openMenu(page, "Tools");
  await dropdown
    .locator('[data-testid="menu-item-project-asset-browser"]')
    .click();
  await expect(
    page.locator('[data-testid="project-asset-browser"]'),
  ).toBeVisible({ timeout: 30_000 });
}

/** Toggle the Tileset Panel on through the Tools menu. */
async function toggleTilesetPanel(page: Page): Promise<Locator> {
  const dropdown = await openMenu(page, "Tools");
  await dropdown.locator('[data-testid="menu-item-tileset-panel"]').click();
  const panel = page.locator('[data-testid="tileset-panel"]');
  await panel.scrollIntoViewIfNeeded();
  await expect(panel).toBeVisible({ timeout: 30_000 });
  return panel;
}

/** Create the level asset through the ProjectAssetBrowser dialogs. */
async function createLevelViaBrowser(page: Page): Promise<Locator> {
  const browser = page.locator('[data-testid="project-asset-browser"]');
  await browser.locator('[data-testid="create-asset-btn"]').click();
  const nameDialog = page.locator('[data-testid="prompt-dialog"]');
  await expect(nameDialog).toBeVisible({ timeout: 10_000 });
  await submitPromptStep(page, "Create Scene Asset", LEVEL_NAME);
  await submitPromptStep(page, "Scene Asset Role", "level");

  const row = page
    .locator('[data-testid^="asset-row-"]')
    .filter({ hasText: LEVEL_NAME });
  await expect(row).toBeVisible({ timeout: 30_000 });
  return row;
}

/**
 * Create one level layer through the TilesetPanel creation form:
 * pick the kind first (a re-render could reset a pre-filled name),
 * then name, tileset (tile/auto only) and source (auto only).
 */
async function createLayerViaPanel(
  panel: Locator,
  args: {
    kind: "tile" | "auto" | "int_grid";
    name: string;
    tilesetLabel?: string;
    sourceLabel?: string;
  },
): Promise<void> {
  await panel.scrollIntoViewIfNeeded();
  await panel
    .locator('[data-testid="tile-layer-kind"]')
    .selectOption({ value: args.kind });
  const nameInput = panel.locator('[data-testid="tile-layer-name"]');
  await nameInput.fill(args.name);
  await expect(nameInput).toHaveValue(args.name);
  if (args.tilesetLabel !== undefined) {
    await panel
      .locator('[data-testid="tile-layer-tileset"]')
      .selectOption({ label: args.tilesetLabel });
    await expect(nameInput).toHaveValue(args.name);
  }
  if (args.sourceLabel !== undefined) {
    await panel
      .locator('[data-testid="tile-layer-source"]')
      .selectOption({ label: args.sourceLabel });
    await expect(nameInput).toHaveValue(args.name);
  }
  const createBtn = panel.locator('[data-testid="tile-layer-create-btn"]');
  await expect(createBtn).toBeEnabled({ timeout: 30_000 });
  await createBtn.click();

  const layersList = panel.locator('[data-testid="tileset-layers-list"]');
  await expect(layersList).toBeVisible({ timeout: 30_000 });
  await expect(layersList).toContainText(args.name);
  await expect(layersList).toContainText(args.kind);
  log117("layer-created", { kind: args.kind, name: args.name });
}

test.describe("TASK-117 Auto/IntGrid layers by GUI", () => {
  test("AC1: create auto and int_grid layers in authoring, see them in Layers, reload persists", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    await boot(page);

    // ── Setup through the real GUI (TASK-96 journey) ──────────────
    await enterAuthoring(page);
    const panel = await toggleTilesetPanel(page);
    await expect(panel).toContainText("Tilesets");
    log117("authoring-panel-mounted", {});

    await panel.getByRole("button", { name: /New Tileset/ }).click();
    await panel.getByPlaceholder("Name", { exact: true }).fill(TILESET_NAME);
    await expect(panel.getByPlaceholder("Name", { exact: true })).toHaveValue(
      TILESET_NAME,
    );
    await panel.getByPlaceholder(/Image path/).fill(IMAGE_REF);
    await expect(panel.getByPlaceholder(/Image path/)).toHaveValue(IMAGE_REF);
    await panel.getByRole("button", { name: "Create", exact: true }).click();
    await expect(
      panel.locator("ul li").filter({ hasText: TILESET_NAME }),
    ).toBeVisible({ timeout: 30_000 });
    log117("tileset-created", { name: TILESET_NAME });

    const levelRow = await createLevelViaBrowser(page);
    await levelRow.locator('[data-testid="asset-open-btn"]').click();
    await expect(
      page.locator('[data-testid="asset-authoring-view"]'),
    ).toBeVisible({ timeout: 30_000 });
    await expect(page.locator('[data-testid="tab-layers"]')).toBeVisible({
      timeout: 30_000,
    });
    log117("level-opened", { name: LEVEL_NAME });

    // ── AC1: create tile (source layer), auto and int_grid ────────
    await createLayerViaPanel(panel, {
      kind: "tile",
      name: TILE_LAYER_NAME,
      tilesetLabel: TILESET_NAME,
    });

    await createLayerViaPanel(panel, {
      kind: "auto",
      name: AUTO_LAYER_NAME,
      tilesetLabel: TILESET_NAME,
      sourceLabel: TILE_LAYER_NAME,
    });

    // IntGrid needs no tileset: the tileset control must be gone.
    await panel.scrollIntoViewIfNeeded();
    await panel
      .locator('[data-testid="tile-layer-kind"]')
      .selectOption({ value: "int_grid" });
    await expect(
      panel.locator('[data-testid="tile-layer-tileset"]'),
    ).toHaveCount(0);
    await createLayerViaPanel(panel, {
      kind: "int_grid",
      name: INTGRID_LAYER_NAME,
    });
    log117("ac1-layers-created", { layers: "tile,auto,int_grid" });

    // Wait until the panel's writes are actually persisted (bridge read)
    // before reloading: the panel list above can reflect local state while
    // a creation write is still in flight, and reloading then loses it
    // (observed: Layers (2) of 3). The authoring Save button does not
    // cover panel layer creation — it stays disabled — so persistence is
    // asserted through the same bridge read used below.
    await expect
      .poll(
        async () =>
          page.evaluate(async (names: string[]) => {
            const w = window as any;
            const doc = JSON.parse(await (w as any).__editorTest__.get_asset_document_json());
            const have = new Set(
              (doc.layers ?? []).map((l: any) => l.name as string),
            );
            return names.every((n) => have.has(n));
          }, [TILE_LAYER_NAME, AUTO_LAYER_NAME, INTGRID_LAYER_NAME]),
        { timeout: 30_000 },
      )
      .toBe(true);
    log117("persisted-before-reload", { layers: 3 });

    // ── Reload + reopen (authoring doc prop refreshes on reload) ──
    await page.reload();
    await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
      timeout: WASM_LOAD_TIMEOUT,
    });
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    await page.waitForTimeout(1000);

    const fileMenu = await openMenu(page, "File");
    await fileMenu.locator('[data-testid="load-btn"]').click();
    await page.waitForTimeout(2000);

    await enterAuthoring(page);
    await toggleTilesetPanel(page);
    const row2 = page
      .locator('[data-testid^="asset-row-"]')
      .filter({ hasText: LEVEL_NAME });
    await expect(row2).toBeVisible({ timeout: 30_000 });
    await row2.locator('[data-testid="asset-open-btn"]').click();
    await expect(
      page.locator('[data-testid="asset-authoring-view"]'),
    ).toBeVisible({ timeout: 30_000 });
    await expect(page.locator('[data-testid="tab-layers"]')).toContainText(
      "Layers (3)",
      { timeout: 30_000 },
    );
    log117("level-reopened", { name: LEVEL_NAME, layers: 3 });

    // Expected ids from the persisted document (read-only bridge
    // read) so the detail assertions compare real state.
    const expected = await page.evaluate(
      async (args: { autoLayer: string; tileLayer: string }) => {
        const w = window as any;
        const doc = JSON.parse(await (w as any).__editorTest__.get_asset_document_json());
        const layers = doc.layers ?? [];
        const auto = layers.find(
          (l: any) => l.kind === "auto" && l.name === args.autoLayer,
        );
        const tile = layers.find(
          (l: any) => l.kind === "tile" && l.name === args.tileLayer,
        );
        return {
          autoTilesetId: auto?.tileset_id ?? "",
          autoSourceId: auto?.source_layer_id ?? "",
          tileId: tile?.id ?? "",
        };
      },
      { autoLayer: AUTO_LAYER_NAME, tileLayer: TILE_LAYER_NAME },
    );
    expect(expected.autoTilesetId).not.toBe("");
    expect(expected.tileId).not.toBe("");
    expect(expected.autoSourceId).toBe(expected.tileId);

    // ── AC1 persist: auto + int_grid rows in the Layers panel ─────
    await page.locator('[data-testid="tab-layers"]').click();
    const layersList = page.locator('[data-testid="layers-list"]');
    await expect(layersList).toBeVisible({ timeout: 30_000 });

    const tileRow = page
      .locator('[data-testid^="layer-row-"]')
      .filter({ hasText: TILE_LAYER_NAME });
    await expect(tileRow).toBeVisible({ timeout: 30_000 });
    await expect(tileRow.locator('[data-testid^="layer-kind-"]')).toHaveText(
      "tile",
    );

    const autoRow = page
      .locator('[data-testid^="layer-row-"]')
      .filter({ hasText: AUTO_LAYER_NAME });
    await expect(autoRow).toBeVisible({ timeout: 30_000 });
    await expect(autoRow.locator('[data-testid^="layer-kind-"]')).toHaveText(
      "auto",
    );
    await expect(
      autoRow.locator('[data-testid^="layer-count-"]'),
    ).toContainText("0 tiles");
    log117("ac1-auto-row-visible", { name: AUTO_LAYER_NAME, kind: "auto" });

    await autoRow.click();
    await expect(page.locator('[data-testid="layer-detail-name"]')).toHaveText(
      AUTO_LAYER_NAME,
    );
    await expect(page.locator('[data-testid="layer-detail-kind"]')).toHaveText(
      "auto",
    );
    await expect(
      page.locator('[data-testid="layer-detail-tileset"]'),
    ).toHaveText(expected.autoTilesetId);
    await expect(
      page.locator('[data-testid="layer-detail-source"]'),
    ).toHaveText(expected.autoSourceId);
    await expect(
      page.locator('[data-testid="layer-detail-readonly"]'),
    ).toBeVisible();
    await expect(autoRow.locator('[data-testid^="layer-delete-"]')).toHaveCount(
      0,
    );
    await expect(
      autoRow.locator('[data-testid^="layer-readonly-"]'),
    ).toBeVisible();
    log117("ac1-auto-detail-readonly", {
      tilesetId: expected.autoTilesetId,
      sourceId: expected.autoSourceId,
    });

    const intGridRow = page
      .locator('[data-testid^="layer-row-"]')
      .filter({ hasText: INTGRID_LAYER_NAME });
    await expect(intGridRow).toBeVisible({ timeout: 30_000 });
    await expect(intGridRow.locator('[data-testid^="layer-kind-"]')).toHaveText(
      "int_grid",
    );
    await expect(
      intGridRow.locator('[data-testid^="layer-count-"]'),
    ).toContainText("0 cells");
    log117("ac1-intgrid-row-visible", {
      name: INTGRID_LAYER_NAME,
      kind: "int_grid",
    });

    await intGridRow.click();
    await expect(page.locator('[data-testid="layer-detail-name"]')).toHaveText(
      INTGRID_LAYER_NAME,
    );
    await expect(page.locator('[data-testid="layer-detail-kind"]')).toHaveText(
      "int_grid",
    );
    await expect(
      page.locator('[data-testid="layer-detail-count"]'),
    ).toContainText("0 cells");
    await expect(
      page.locator('[data-testid="layer-detail-readonly"]'),
    ).toBeVisible();
    await expect(
      intGridRow.locator('[data-testid^="layer-delete-"]'),
    ).toHaveCount(0);
    await expect(
      intGridRow.locator('[data-testid^="layer-readonly-"]'),
    ).toBeVisible();
    log117("ac1-intgrid-detail-readonly", {});

    // ── Read-only bridge cross-check of document + list API ───────
    const check = await page.evaluate(
      async (args: { autoLayer: string; intGridLayer: string }) => {
        const w = window as any;
        const docJson = await (w as any).__editorTest__.get_asset_document_json();
        const doc = JSON.parse(docJson);
        const listedRaw = await (w as any).__editorTest__.list_scene_instance_layers_wasm(docJson);
        const listed =
          typeof listedRaw === "string" ? JSON.parse(listedRaw) : listedRaw;
        const entries = Array.isArray(listed) ? listed : [];
        const autoEntry = entries.find((l: any) => l.name === args.autoLayer);
        const intGridEntry = entries.find(
          (l: any) => l.name === args.intGridLayer,
        );
        const docAuto = (doc.layers ?? []).find(
          (l: any) => l.kind === "auto" && l.name === args.autoLayer,
        );
        const docIntGrid = (doc.layers ?? []).find(
          (l: any) => l.kind === "int_grid" && l.name === args.intGridLayer,
        );
        return {
          listedCount: entries.length,
          autoKind: autoEntry?.kind ?? "",
          autoSourceId: autoEntry?.source_layer_id ?? "",
          autoTilesetId: autoEntry?.tileset_id ?? "",
          intGridKind: intGridEntry?.kind ?? "",
          intGridTileCount: intGridEntry?.tile_count ?? -1,
          docAutoSourceId: docAuto?.source_layer_id ?? "",
          docAutoTilesetId: docAuto?.tileset_id ?? "",
          docIntGridPresent: docIntGrid !== undefined,
        };
      },
      { autoLayer: AUTO_LAYER_NAME, intGridLayer: INTGRID_LAYER_NAME },
    );
    expect(check.listedCount).toBe(3);
    expect(check.autoKind).toBe("auto");
    expect(check.autoSourceId).toBe(check.docAutoSourceId);
    expect(check.autoSourceId).toBe(expected.tileId);
    expect(check.autoTilesetId).toBe(check.docAutoTilesetId);
    expect(check.intGridKind).toBe("int_grid");
    expect(check.intGridTileCount).toBe(0);
    expect(check.docIntGridPresent).toBe(true);
    log117("bridge-cross-check", check);
  });
});
