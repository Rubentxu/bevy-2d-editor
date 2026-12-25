import { test, expect, type Page } from "@playwright/test";
import { readFile } from "node:fs/promises";

/**
 * TASK-37 Playwright round-trip: import a real `.bsn` resource through
 * the UI, export it back to `.bsn`, re-import the exported text, and
 * spot-check semantics through UI-visible state (asset rows, hierarchy,
 * downloaded files). The sample carries an unknown component
 * (`mystery.Bar`) and nested `game.Health` fields — both must survive
 * two export generations via opaque passthrough (Rust corpus:
 * `crates/editor-bevy/tests/bsn_roundtrip_corpus.rs`).
 */
const SAMPLE_BSN = `bsn!{
#root
    Name("Hero")
    Transform { translation: Vec2::new(10, 20), rotation: 0.5, scale: Vec2::new(2, 2) }
    game.Health { "hp": 100, "regen": { "rate": 2 }, "tags": ("a", "b"), "note": null }
    mystery.Bar { "baz": "x", "nested": { "deep": (1, null, true) } }
    Children [
    bsn!{
    #sword
        Name("Sword")
    }
    ]
}
`;

async function activeTestId(page: Page): Promise<string | null> {
  return page.evaluate(
    () => document.activeElement?.getAttribute("data-testid") ?? null,
  );
}

async function expectActive(page: Page, testId: string): Promise<void> {
  await expect.poll(() => activeTestId(page)).toBe(testId);
}

async function importBsnViaUi(
  page: Page,
  fileName: string,
  content: string,
  assetName: string,
): Promise<void> {
  await page.getByTestId("bsn-file-input").setInputFiles({
    name: fileName,
    mimeType: "text/plain",
    buffer: Buffer.from(content, "utf-8"),
  });
  const input = page.locator('[data-testid="prompt-dialog-input"]');
  await expect(input).toBeVisible();
  await expectActive(page, "prompt-dialog-input");
  await input.fill(assetName);
  await expect(input).toHaveValue(assetName);
  await page.locator('[data-testid="prompt-dialog-confirm-btn"]').click();
  const alert = page.locator('[data-testid="confirm-dialog"]');
  await expect(alert).toBeVisible();
  await expect(alert).toContainText("Imported");
  await expectActive(page, "confirm-dialog-cancel-btn");
  await page.locator('[data-testid="confirm-dialog-confirm-btn"]').click();
}

function assetRow(page: Page, name: string) {
  return page.locator('[data-testid^="asset-row-"]').filter({ hasText: name });
}

async function exportBsnViaUi(page: Page, name: string): Promise<string> {
  const row = assetRow(page, name);
  await expect(row).toBeVisible();
  const [download] = await Promise.all([
    page.waitForEvent("download"),
    row.getByTestId("asset-export-bsn-btn").click(),
  ]);
  const path = await download.path();
  expect(path, "export must produce a downloadable file").toBeTruthy();
  return readFile(path!, "utf-8");
}

const WASM_LOAD_TIMEOUT = 120_000;

test.describe("BSN import/export round-trip", { tag: ["@domain"] }, () => {
  test.beforeEach(async ({ page }) => {
    // ?skip-welcome=1 keeps the first-visit overlay out of the way
    // (see tests/helpers/welcome-state.ts).
    await page.goto("/?skip-welcome=1");
    // Wait for the WASM engine bridge, load a project, then switch to
    // asset-authoring mode (the mode that mounts the asset browser).
    await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
      timeout: WASM_LOAD_TIMEOUT,
    });
    await page.waitForFunction(
      () =>
        typeof (window as any).__editorTest__.import_bsn_asset_wasm === "function" &&
        typeof (window as any).__editorTest__.export_asset_to_bsn_wasm === "function",
      undefined,
      { timeout: WASM_LOAD_TIMEOUT },
    );
    // Fresh browser profiles have no project.json yet; load is
    // best-effort (asset creation initializes the catalog).
    await page.evaluate(async () => {
      try {
        await (window as any).__editorTest__.load_project();
      } catch {
        /* no saved project in this profile */
      }
    });
    await page.waitForTimeout(500);
    await page.evaluate(() =>
      (window as any).__setEditorMode?.("asset-authoring"),
    );
    await page
      .locator('[data-testid="project-asset-browser"]')
      .first()
      .waitFor({ state: "visible", timeout: WASM_LOAD_TIMEOUT });
  });

  test("import -> export -> re-import preserves unknown components", async ({
    page,
  }) => {
    // 1. Import the real resource through the file picker + name dialog.
    await importBsnViaUi(page, "hero.bsn", SAMPLE_BSN, "bsnrt-alpha");
    await expect(assetRow(page, "bsnrt-alpha")).toBeVisible();

    // 2. Open it: the authoring view lists the imported entities.
    await assetRow(page, "bsnrt-alpha").getByTestId("asset-open-btn").click();
    await expect(page.getByText("Entities (2)")).toBeVisible();
    await expect(page.getByText("Relationships (1)")).toBeVisible();
    await expect(page.locator("body")).toContainText("Hero");
    await expect(page.locator("body")).toContainText("Sword");

    // 3. Export back to .bsn and spot-check the downloaded semantics.
    const exported = await exportBsnViaUi(page, "bsnrt-alpha");
    expect(exported).toContain("#root");
    expect(exported).toContain('Name("Hero")');
    expect(exported).toContain("mystery.Bar");
    expect(exported).toContain("game.Health");
    expect(exported).toContain("#sword");

    // 4. Re-import the exported text as a second asset and open it.
    await importBsnViaUi(page, "hero-copy.bsn", exported, "bsnrt-beta");
    await expect(assetRow(page, "bsnrt-beta")).toBeVisible();
    await assetRow(page, "bsnrt-beta").getByTestId("asset-open-btn").click();
    await expect(page.getByText("Entities (2)")).toBeVisible();
    await expect(page.locator("body")).toContainText("Hero");

    // 5. Second-generation export still carries the unknown component
    //    (passthrough is stable, not a one-shot rescue).
    const reExported = await exportBsnViaUi(page, "bsnrt-beta");
    expect(reExported).toContain("mystery.Bar");
    expect(reExported).toContain("game.Health");
    expect(reExported).toContain('Name("Hero")');
  });
});
