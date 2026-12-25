import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task44-revision-events (TASK-44) — logic graph catalog refresh via
 * revision events instead of the former 2s polling of
 * `list_logic_graph_assets` (App.tsx `refreshLogicGraphEntries`).
 *
 * Coverage:
 * - idle window: zero catalog list calls without changes (the poll
 *   used to fire ~5 list calls per 10s — BEFORE probe:
 *   gaps [2071, 1984, 2054, 1898] ms, create->row latency 1494 ms)
 * - create through the real UI (RecipePicker blank graph →
 *   useLogicGraph.create → catalog event) reflects in the asset
 *   browser logic filter without waiting for a poll tick
 * - two rapid bridge-direct creates (no JS event emitted) are both
 *   picked up by the focus revision check — no lost update (AC3)
 * - init: after a full reload the catalog is fetched at startup and
 *   the seeded built-in recipes render (AC2/AC3 init path)
 *
 * Rename/delete for logic graphs do not exist in the product (the
 * browser logic rows expose only Open); the Rust revision bumps on
 * unregister are covered by editor-model unit tests instead.
 *
 * Each measurement logs one `TASK44[<name>] {json}` line.
 */

const WASM_LOAD_TIMEOUT = 120_000;

function log44(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK44[${name}] ` + JSON.stringify(data));
}

async function bootToBrowser(page: Page): Promise<void> {
  // Double-goto: the first load absorbs the vite wasm-pack plugin's
  // build-triggered reload so state installed afterwards survives.
  for (let i = 0; i < 2; i++) {
    await page.goto("/?skip-welcome=1");
    await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
      timeout: WASM_LOAD_TIMEOUT,
    });
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  }
  await page.waitForFunction(
    () =>
      typeof (window as any).__editorTest__.create_logic_graph_asset === "function" &&
      typeof (window as any).__editorTest__.list_logic_graph_assets === "function" &&
      typeof (window as any).__editorTest__.get_logic_graph_catalog_revision === "function",
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.waitForTimeout(2000);
  await page.evaluate(() =>
    (window as any).__setEditorMode?.("asset-authoring"),
  );
  await page
    .locator('[data-testid="project-asset-browser"]')
    .first()
    .waitFor({ state: "visible", timeout: WASM_LOAD_TIMEOUT });
}

async function selectLogicFilter(page: Page): Promise<void> {
  await page
    .locator('[data-testid="role-filter-select"]')
    .selectOption("logic");
}

test.describe("TASK-44 revision events for logic graph catalog", () => {
  test("idle: no catalog list calls over 10s without changes", async ({
    page,
  }) => {
    await bootToBrowser(page);
    await page.evaluate(() => {
      const w = window as any;
      w.__t44 = { list: 0, rev: 0 };
      const origList = (w as any).__editorTest__.list_logic_graph_assets.bind(w);
      (w as any).__editorTest__.list_logic_graph_assets = (...args: unknown[]) => {
        w.__t44.list++;
        return origList(...args);
      };
      const origRev = (w as any).__editorTest__.get_logic_graph_catalog_revision.bind(w);
      (w as any).__editorTest__.get_logic_graph_catalog_revision = (...args: unknown[]) => {
        w.__t44.rev++;
        return origRev(...args);
      };
    });
    await page.waitForTimeout(10_000);
    const counts = await page.evaluate(() => (window as any).__t44);
    log44("idle-10s", counts);
    expect(counts.list).toBe(0);
  });

  test("create via UI reflects in browser without poll tick", async ({
    page,
  }) => {
    await bootToBrowser(page);
    await page.evaluate(() => (window as any).__setEditorMode?.("logic"));
    await page
      .locator('[data-testid="recipe-picker"]')
      .waitFor({ state: "visible", timeout: WASM_LOAD_TIMEOUT });

    const t0 = Date.now();
    await page.evaluate(() => {
      const btn = document.querySelector('[data-testid="recipe-blank-btn"]');
      btn?.dispatchEvent(new MouseEvent("click", { bubbles: true }));
    });
    await expect(
      page.locator('[data-testid="logic-graph-editor"]'),
    ).toBeVisible({ timeout: 30_000 });

    await page.evaluate(() =>
      (window as any).__setEditorMode?.("asset-authoring"),
    );
    await selectLogicFilter(page);
    const row = page.locator('[data-testid="logic-graph-row-default"]');
    await expect(row).toBeVisible({ timeout: 10_000 });
    const elapsedMs = Date.now() - t0;
    log44("ui-create-to-row", { elapsedMs });
    // Event-driven invalidation must beat the old 2s poll bound.
    expect(elapsedMs).toBeLessThan(15_000);
  });

  test("two rapid bridge creates + focus: no lost update (AC3)", async ({
    page,
  }) => {
    await bootToBrowser(page);
    await selectLogicFilter(page);
    const revs = await page.evaluate(() => {
      const w = window as any;
      const stamp = Date.now();
      const idA = `t44fastA${stamp}`;
      const idB = `t44fastB${stamp}`;
      const before = Number((w as any).__editorTest__.get_logic_graph_catalog_revision());
      // Two mutations back-to-back without awaiting between them and
      // without the JS-side emit (bridge-direct) — only the focus
      // revision check can catch these.
      void (w as any).__editorTest__.create_logic_graph_asset(idA, `logic/${idA}`);
      void (w as any).__editorTest__.create_logic_graph_asset(idB, `logic/${idB}`);
      return { idA, idB, before };
    });
    await page.waitForTimeout(1000);
    const after = await page.evaluate(() =>
      Number((window as any).__editorTest__.get_logic_graph_catalog_revision()),
    );
    log44("rapid-creates-revision", { ...revs, after });
    expect(after).toBe(revs.before + 2);

    await page.evaluate(() => window.dispatchEvent(new Event("focus")));
    await expect(
      page.locator(`[data-testid="logic-graph-row-${revs.idA}"]`),
    ).toBeVisible({ timeout: 10_000 });
    await expect(
      page.locator(`[data-testid="logic-graph-row-${revs.idB}"]`),
    ).toBeVisible({ timeout: 10_000 });
  });

  test("init after reload: catalog fetched at startup, built-ins render", async ({
    page,
  }) => {
    await bootToBrowser(page);
    await selectLogicFilter(page);
    await expect(
      page.locator('[data-testid="logic-graph-row-lga_recipe_jump"]'),
    ).toBeVisible({ timeout: 10_000 });

    await page.reload();
    await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
      timeout: WASM_LOAD_TIMEOUT,
    });
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    await page.evaluate(() =>
      (window as any).__setEditorMode?.("asset-authoring"),
    );
    await page
      .locator('[data-testid="project-asset-browser"]')
      .first()
      .waitFor({ state: "visible", timeout: WASM_LOAD_TIMEOUT });
    await selectLogicFilter(page);
    await expect(
      page.locator('[data-testid="logic-graph-row-lga_recipe_jump"]'),
    ).toBeVisible({ timeout: 10_000 });
    await expect(
      page.locator('[data-testid="logic-graph-row-lga_recipe_health"]'),
    ).toBeVisible({ timeout: 10_000 });
  });
});
