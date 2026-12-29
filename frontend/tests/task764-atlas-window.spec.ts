/**
 * TASK-764 — revisar el empaquetado y sus páginas en Atlas a ventana
 * completa.
 *
 * Drives the real Atlas Studio inside the shared full-window
 * StudioWindow (TASK-758) over the Rust/WASM engine (own vite port via
 * playwright.task764.config.ts):
 * - AC1: sources on the left, enlargeable sheets in the centre and
 *   options on the right (three panes side by side at 1280x720 and
 *   1500x960, no overlap/overflow); reciprocal selection between a
 *   source and its plan rectangle; occupancy, frame coordinates and
 *   the "plan pendiente de recalcular" state shown.
 * - AC2: the Rust plan for hero 32x24 + tile 16x24 with padding 2 is
 *   compared with the native reference (`editor-scene-cli atlas-pack`
 *   on 32x24 / 16x24 PNGs, --no-trim): 56x28 sheet, 73.5 % occupancy,
 *   hero at (2,2,32,24), tile at (38,2,16,24). Arithmetic: every frame
 *   is inflated by the padding ring (36x28 + 20x28 side by side) and
 *   the sheet extent includes the trailing ring (38+16+2=56, 2+24+2=28);
 *   occupancy = canonical area 32*24 + 16*24 = 1152 over sheet area
 *   56*28 = 1568 = 73.47 %, i.e. 73.5 %. No variation is accepted: the
 *   geometry equality assertion fails if GUI and CLI drift.
 * - AC3: MaxRects, Grid, multi-sheet and exceeded limits; Undo
 *   recovers the previous plan; the panel identifies when pixels or
 *   sheet files are still missing (GUI state is geometry-only until
 *   atlas-pack writes atlas_<n>.png + plan.json).
 */
import { expect, test, type Page } from "@playwright/test";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { PNG } from "pngjs";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { openMenu } from "./helpers/canonical-ui";

const WASM_LOAD_TIMEOUT = 120_000;
const REPO = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "..",
  "..",
);

const CUSTOM_SCENE = {
  version: "0.1",
  scene_id: "task764-atlas-scene",
  name: "Task764 Atlas Scene",
  entities: [
    {
      id: "atlas-target",
      name: "Hero",
      components: [
        { type_id: "editor.Name", values: { name: "Hero" } },
        {
          type_id: "editor.Transform2D",
          values: {
            translation: { x: 0, y: 0 },
            rotation: 0,
            scale: { x: 1, y: 1 },
          },
        },
      ],
    },
  ],
};

async function bootEditor(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.evaluate(() => {
    document.querySelector('[data-testid="welcome-overlay"]')?.remove();
  });
  await page.waitForFunction(
    () => typeof (window as any).__editorTest__?.load_scene_json === "function",
    undefined,
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.evaluate((scene) => {
    (window as any).__editorTest__.load_scene_json(JSON.stringify(scene));
  }, CUSTOM_SCENE);
  await expect(
    page.locator('[data-testid="hierarchy-entity-atlas-target"]'),
  ).toBeVisible({ timeout: 30_000 });
}

async function openAtlasWindow(page: Page): Promise<void> {
  const toolsMenu = await openMenu(page, "tools");
  await toolsMenu.locator('[data-testid="menu-item-atlas-studio"]').click();
  await expect(page.locator('[data-testid="studio-window"]')).toBeVisible({
    timeout: 30_000,
  });
  await expect(page.locator('[data-testid="studio-window"]')).toHaveAttribute(
    "data-studio",
    "atlas",
  );
  await expect(
    page.locator('[data-testid="atlas-studio-panel"]'),
  ).toBeVisible();
  await expect(page.locator('[data-testid="editor-shell"]')).toBeHidden();
}

async function addFrame(
  page: Page,
  id: string,
  w: number,
  h: number,
): Promise<void> {
  await page.locator('[data-testid="atlas-add-id"]').fill(id);
  await page.locator('[data-testid="atlas-add-w"]').fill(String(w));
  await page.locator('[data-testid="atlas-add-h"]').fill(String(h));
  await page.locator('[data-testid="atlas-add-button"]').click();
  await expect(page.locator(`[data-testid="atlas-source-${id}"]`)).toBeVisible({
    timeout: 30_000,
  });
}

async function applyOptionsAndRepack(page: Page): Promise<void> {
  await page.locator('[data-testid="atlas-apply-options"]').click();
  await page.locator('[data-testid="atlas-repack"]').click();
}

/** Persisted atlas studio state + Rust occupancy through the production bridge. */
async function readAtlas(
  page: Page,
): Promise<{ state: any; occupancy: number | null }> {
  return page.evaluate(() => {
    const raw = (window as any).__editorTest__.get_atlas_studio();
    const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
    return {
      state: parsed?.state ?? null,
      occupancy:
        typeof parsed?.occupancy === "number" ? parsed.occupancy : null,
    };
  });
}

function rectOf(frame: any): [number, number, number, number] {
  return [
    frame.atlas_rect.x,
    frame.atlas_rect.y,
    frame.atlas_rect.w,
    frame.atlas_rect.h,
  ];
}

/** Canonical frame geometry in a stable order (ids sorted). */
function geometryOfPlan(plan: any): any[] {
  return plan.frames
    .filter((f: any) => f.canonical_id === f.id)
    .map((f: any) => ({
      id: f.id,
      atlas_index: f.atlas_index,
      rect: rectOf(f),
      rotation: f.rotation,
    }))
    .sort((a: any, b: any) => a.id.localeCompare(b.id));
}

async function assertThreePaneLayout(page: Page, label: string): Promise<void> {
  const windowBox = await page
    .locator('[data-testid="studio-window"]')
    .boundingBox();
  expect(windowBox, `${label}: studio window drawn`).not.toBeNull();
  const sources = await page
    .locator('[data-testid="atlas-sources-pane"]')
    .boundingBox();
  const sheets = await page
    .locator('[data-testid="atlas-sheets-pane"]')
    .boundingBox();
  const options = await page
    .locator('[data-testid="atlas-options-pane"]')
    .boundingBox();
  expect(
    sources && sheets && options,
    `${label}: three atlas panes drawn`,
  ).toBeTruthy();
  expect(
    sources!.x + sources!.width,
    `${label}: sources left of sheets`,
  ).toBeLessThanOrEqual(sheets!.x + 1);
  expect(
    sheets!.x + sheets!.width,
    `${label}: sheets left of options`,
  ).toBeLessThanOrEqual(options!.x + 1);
  for (const [name, box] of [
    ["sources", sources!],
    ["sheets", sheets!],
    ["options", options!],
  ] as const) {
    expect(box.x, `${label}: ${name} inside window`).toBeGreaterThanOrEqual(0);
    expect(
      box.x + box.width,
      `${label}: ${name} right edge inside window`,
    ).toBeLessThanOrEqual(windowBox!.width + 1);
    expect(
      box.y + box.height,
      `${label}: ${name} bottom inside window`,
    ).toBeLessThanOrEqual(windowBox!.height + 1);
  }
  const noHorizontalOverflow = await page
    .locator('[data-testid="studio-window"]')
    .evaluate((el) => el.scrollWidth <= el.clientWidth + 1);
  expect(
    noHorizontalOverflow,
    `${label}: studio window has no horizontal overflow`,
  ).toBe(true);
}

function resolveSceneCli(): string {
  const candidates = [
    process.env.EDITOR_SCENE_CLI,
    process.env.CARGO_TARGET_DIR
      ? path.join(process.env.CARGO_TARGET_DIR, "debug/editor-scene-cli")
      : undefined,
    path.join(REPO, "target/debug/editor-scene-cli"),
    path.join(REPO, "target/release/editor-scene-cli"),
  ].filter((p): p is string => !!p);
  const found = candidates.find((p) => fs.existsSync(p));
  if (!found) {
    throw new Error(
      "editor-scene-cli binary not found; set EDITOR_SCENE_CLI or CARGO_TARGET_DIR",
    );
  }
  return found;
}

function runCli(argv: string[]) {
  const r = spawnSync(resolveSceneCli(), argv, {
    encoding: "utf8",
    timeout: 60_000,
  });
  return {
    status: r.status,
    stdout: r.stdout ?? "",
    stderr: r.stderr ?? "",
  };
}

function parseEnvelope(text: string): any {
  for (const line of text.split("\n")) {
    const trimmed = line.trim();
    if (!trimmed.startsWith("{")) continue;
    try {
      const parsed = JSON.parse(trimmed);
      if (parsed && typeof parsed === "object" && "ok" in parsed) return parsed;
    } catch {
      // keep scanning lines (warnings may precede the JSON envelope)
    }
  }
  return null;
}

function writeSolidPng(
  file: string,
  w: number,
  h: number,
  rgb: [number, number, number],
): void {
  const png = new PNG({ width: w, height: h });
  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      const i = (w * y + x) << 2;
      png.data[i] = rgb[0];
      png.data[i + 1] = rgb[1];
      png.data[i + 2] = rgb[2];
      png.data[i + 3] = 255;
    }
  }
  fs.writeFileSync(file, PNG.sync.write(png));
}

test.describe("TASK-764 Atlas Studio a ventana completa", () => {
  test("AC1: fuentes | hojas ampliables | opciones, selección recíproca, ocupación, coordenadas y plan pendiente", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await bootEditor(page);
    await openAtlasWindow(page);

    // Full-window Atlas: the scene shell is hidden behind the shared window.
    await expect(page.locator('[data-testid="studio-window"]')).toHaveAttribute(
      "data-studio",
      "atlas",
    );

    await addFrame(page, "hero", 32, 24);
    await addFrame(page, "tile", 16, 24);

    // Freshly edited sources: the stored plan is explicitly pending Repack.
    await expect(
      page.locator('[data-testid="atlas-plan-state"]'),
    ).toContainText("Plan pendiente de recalcular");

    await page.locator('[data-testid="atlas-padding"]').fill("2");
    await applyOptionsAndRepack(page);
    await expect(
      page.locator('[data-testid="atlas-plan-summary"]'),
    ).toContainText("Sheets: 1", { timeout: 30_000 });
    await expect(
      page.locator('[data-testid="atlas-plan-summary"]'),
    ).toContainText("Occupancy: 73.5%");
    await expect(
      page.locator('[data-testid="atlas-plan-state"]'),
    ).toContainText("Plan vigente");

    // Three panes side by side, full-window, at both reference viewports.
    await assertThreePaneLayout(page, "1280x720");
    await page.setViewportSize({ width: 1500, height: 960 });
    await assertThreePaneLayout(page, "1500x960");

    // Reciprocal selection: source -> highlighted rectangle + coordinates.
    const sourceHero = page.locator('[data-testid="atlas-source-hero"]');
    const sourceTile = page.locator('[data-testid="atlas-source-tile"]');
    const rectHero = page.locator('[data-testid="atlas-rect-hero"]');
    const rectTile = page.locator('[data-testid="atlas-rect-tile"]');
    const readout = page.locator('[data-testid="atlas-selected-frame"]');

    await sourceHero.click();
    await expect(sourceHero).toHaveAttribute("aria-pressed", "true");
    await expect(rectHero).toHaveAttribute("data-selected", "true");
    await expect(rectTile).toHaveAttribute("data-selected", "false");
    await expect(readout).toContainText("hero");
    await expect(readout).toContainText("hoja 0");
    await expect(readout).toContainText("(2, 2) 32×24");

    // ...and rectangle click selects its source (reciprocal direction).
    await rectTile.click();
    await expect(sourceTile).toHaveAttribute("aria-pressed", "true");
    await expect(sourceHero).toHaveAttribute("aria-pressed", "false");
    await expect(rectTile).toHaveAttribute("data-selected", "true");
    await expect(rectHero).toHaveAttribute("data-selected", "false");
    await expect(readout).toContainText("tile");
    await expect(readout).toContainText("(38, 2) 16×24");

    // Enlargeable sheets: 56x28 sheet at 400 % (224x112 CSS px), zoomable.
    const sheetSvg = page.locator('[data-testid="atlas-sheet-svg-0"]');
    await expect(page.locator('[data-testid="atlas-zoom-level"]')).toHaveText(
      "400%",
    );
    await expect(sheetSvg).toHaveAttribute("width", "224");
    await expect(sheetSvg).toHaveAttribute("height", "112");
    await page.locator('[data-testid="atlas-zoom-in"]').click();
    await expect(page.locator('[data-testid="atlas-zoom-level"]')).toHaveText(
      "800%",
    );
    await expect(sheetSvg).toHaveAttribute("width", "448");
    await page.locator('[data-testid="atlas-zoom-out"]').click();
    await page.locator('[data-testid="atlas-zoom-out"]').click();
    await expect(page.locator('[data-testid="atlas-zoom-level"]')).toHaveText(
      "200%",
    );
    await expect(sheetSvg).toHaveAttribute("width", "112");
    await page.locator('[data-testid="atlas-zoom-reset"]').click();
    await expect(page.locator('[data-testid="atlas-zoom-level"]')).toHaveText(
      "400%",
    );
    await expect(sheetSvg).toHaveAttribute("width", "224");

    // Any source edit invalidates the plan again: pending indicator returns.
    await addFrame(page, "extra", 8, 8);
    await expect(
      page.locator('[data-testid="atlas-plan-state"]'),
    ).toContainText("Plan pendiente de recalcular");
    await expect(
      page.locator('[data-testid="atlas-plan-summary"]'),
    ).toHaveCount(0);

    expect(pageErrors, "no page errors in the AC1 journey").toEqual([]);
  });

  test("AC2: plan Rust hero 32×24 + tile 16×24 @ padding 2 = 56×28 y 73,5 %, paridad con atlas-pack", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    // 1) Native reference: batch packer over real PNGs of the same sizes.
    const cliDir = fs.mkdtempSync(path.join(os.tmpdir(), "t764-cli-"));
    const inputDir = path.join(cliDir, "in");
    const outputDir = path.join(cliDir, "out");
    fs.mkdirSync(inputDir, { recursive: true });
    writeSolidPng(path.join(inputDir, "hero.png"), 32, 24, [220, 60, 60]);
    writeSolidPng(path.join(inputDir, "tile.png"), 16, 24, [60, 120, 220]);
    const cli = runCli([
      "atlas-pack",
      "--input-dir",
      inputDir,
      "--output-dir",
      outputDir,
      "--padding",
      "2",
      "--algorithm",
      "maxrects",
      "--no-trim",
    ]);
    const env = parseEnvelope(cli.stdout);
    expect(
      cli.status,
      `editor-scene-cli atlas-pack exit 0 (stderr: ${cli.stderr.slice(0, 300)})`,
    ).toBe(0);
    expect(env?.ok, "atlas-pack envelope ok:true").toBe(true);
    expect(env.sheets).toHaveLength(1);
    expect(env.sheets[0].width).toBe(56);
    expect(env.sheets[0].height).toBe(28);
    // 1152 canonical px / 1568 sheet px = 73.47 % (reference 73.5 %).
    expect(env.occupancy).toBeCloseTo(1152 / 1568, 6);
    expect(env.occupancy * 100).toBeCloseTo(73.5, 1);
    expect(fs.existsSync(path.join(outputDir, "atlas_0.png"))).toBe(true);
    expect(fs.existsSync(path.join(outputDir, "plan.json"))).toBe(true);
    const cliPlan = JSON.parse(
      fs.readFileSync(path.join(outputDir, "plan.json"), "utf8"),
    );
    const cliHero = cliPlan.frames.find((f: any) => f.id === "hero");
    const cliTile = cliPlan.frames.find((f: any) => f.id === "tile");
    expect(rectOf(cliHero)).toEqual([2, 2, 32, 24]);
    expect(rectOf(cliTile)).toEqual([38, 2, 16, 24]);
    expect(cliHero.rotation).toBe("none");
    expect(cliTile.rotation).toBe("none");

    // 2) GUI on the same inputs: identical footprint, coordinates and
    //    occupancy — every variation would fail the equality below.
    await bootEditor(page);
    await openAtlasWindow(page);
    await addFrame(page, "hero", 32, 24);
    await addFrame(page, "tile", 16, 24);
    await page.locator('[data-testid="atlas-padding"]').fill("2");
    await applyOptionsAndRepack(page);
    await expect(
      page.locator('[data-testid="atlas-plan-summary"]'),
    ).toContainText("Sheets: 1", { timeout: 30_000 });
    await expect(
      page.locator('[data-testid="atlas-plan-summary"]'),
    ).toContainText("Occupancy: 73.5%");

    const gui = await readAtlas(page);
    expect(gui.state, "atlas state persisted in document").toBeTruthy();
    const guiSheet = gui.state.plan.sheets[0];
    expect(
      { w: guiSheet.width, h: guiSheet.height },
      "GUI footprint equals the CLI reference footprint",
    ).toEqual({ w: env.sheets[0].width, h: env.sheets[0].height });
    expect(
      gui.occupancy,
      "GUI occupancy comes from the Rust bridge",
    ).not.toBeNull();
    expect(
      gui.occupancy!,
      "GUI occupancy equals the CLI reference occupancy",
    ).toBeCloseTo(env.occupancy, 9);
    expect(
      geometryOfPlan(gui.state.plan),
      "GUI frame geometry equals the CLI reference plan (no variation)",
    ).toEqual(geometryOfPlan(cliPlan));
    expect(gui.state.plan.options.padding).toBe(2);

    // The panel shows the Rust occupancy and the frame coordinates.
    await expect(
      page.locator('[data-testid="atlas-frame-hero"]'),
    ).toContainText("(2, 2, 32×24)");
    await expect(
      page.locator('[data-testid="atlas-frame-tile"]'),
    ).toContainText("(38, 2, 16×24)");

    fs.rmSync(cliDir, { recursive: true, force: true });
    expect(pageErrors, "no page errors in the AC2 journey").toEqual([]);
  });

  test("AC3: MaxRects, Grid, varias hojas y límites excedidos; Undo recupera el plan anterior; píxeles y archivos pendientes", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await bootEditor(page);
    await openAtlasWindow(page);
    await addFrame(page, "hero", 32, 24);
    await addFrame(page, "tile", 16, 24);
    await page.locator('[data-testid="atlas-padding"]').fill("2");
    await applyOptionsAndRepack(page);
    await expect(
      page.locator('[data-testid="atlas-plan-summary"]'),
    ).toContainText("Sheets: 1", { timeout: 30_000 });

    // MaxRects reference (56x28, 73.5 %) + pending pixels/files notice.
    const reference = await readAtlas(page);
    expect(reference.state.plan.options.algorithm).toBe("max_rects");
    expect(
      reference.state.plan.sheets.map((s: any) => [s.width, s.height]),
    ).toEqual([[56, 28]]);
    const fingerprintRef = reference.state.plan.fingerprint;
    const missing = page.locator('[data-testid="atlas-plan-missing"]');
    await expect(missing).toContainText("2 de 2 frame(s) sin imagen fuente");
    await expect(missing).toContainText("atlas-pack");
    expect(
      reference.state.plan.frames.every((f: any) => !f.content_hash),
      "GUI sources carry no pixel content_hash (omitted when empty)",
    ).toBe(true);

    // Grid: uniform 28x36 cell, landscape hero rotated to portrait ->
    // 1 sheet 48x36, occupancy 1152/1728 = 66.7 % (differs from
    // MaxRects only by the grid cell + rotation rule).
    await page.locator('[data-testid="atlas-algorithm"]').selectOption("grid");
    await page.locator('[data-testid="atlas-apply-options"]').click();
    await expect(
      page.locator('[data-testid="atlas-plan-state"]'),
    ).toContainText("Plan pendiente de recalcular");
    await page.locator('[data-testid="atlas-repack"]').click();
    await expect(
      page.locator('[data-testid="atlas-plan-summary"]'),
    ).toContainText("Occupancy: 66.7%", { timeout: 30_000 });
    const grid = await readAtlas(page);
    expect(grid.state.plan.options.algorithm).toBe("grid");
    expect(grid.state.plan.sheets.map((s: any) => [s.width, s.height])).toEqual(
      [[48, 36]],
    );
    const gridHero = grid.state.plan.frames.find((f: any) => f.id === "hero");
    expect(gridHero.rotation).toBe("cw90");
    expect(rectOf(gridHero)).toEqual([2, 2, 24, 32]);
    const gridTile = grid.state.plan.frames.find((f: any) => f.id === "tile");
    expect(gridTile.rotation).toBe("none");
    expect(rectOf(gridTile)).toEqual([30, 2, 16, 24]);
    expect(grid.occupancy!).toBeCloseTo(1152 / 1728, 9);
    await expect(
      page.locator('[data-testid="atlas-frame-hero"]'),
    ).toContainText("(2, 2, 24×32)");
    const fingerprintGrid = grid.state.plan.fingerprint;
    expect(fingerprintGrid).not.toBe(fingerprintRef);

    // Reduced capacity (40x32) opens a second sheet for the tile.
    await page
      .locator('[data-testid="atlas-algorithm"]')
      .selectOption("maxrects");
    await page.locator('[data-testid="atlas-max-width"]').fill("40");
    await page.locator('[data-testid="atlas-max-height"]').fill("32");
    await applyOptionsAndRepack(page);
    await expect(
      page.locator('[data-testid="atlas-plan-summary"]'),
    ).toContainText("Sheets: 2", { timeout: 30_000 });
    const multi = await readAtlas(page);
    expect(
      multi.state.plan.sheets.map((s: any) => [s.width, s.height]),
    ).toEqual([
      [36, 28],
      [20, 28],
    ]);
    expect(
      multi.state.plan.frames.find((f: any) => f.id === "hero").atlas_index,
    ).toBe(0);
    expect(
      multi.state.plan.frames.find((f: any) => f.id === "tile").atlas_index,
    ).toBe(1);
    await expect(page.locator('[data-testid="atlas-sheet-0"]')).toBeVisible();
    await expect(page.locator('[data-testid="atlas-sheet-1"]')).toBeVisible();
    expect(multi.occupancy!).toBeCloseTo(1152 / 1568, 9);
    const fingerprintMulti = multi.state.plan.fingerprint;

    // Undo: first the repack (plan pending), then the options edit —
    // the previous Grid plan is recovered; Redo walks back to the
    // multi-sheet plan.
    await page.locator('[data-testid="atlas-undo"]').click();
    await expect(
      page.locator('[data-testid="atlas-plan-state"]'),
    ).toContainText("Plan pendiente de recalcular");
    expect((await readAtlas(page)).state?.plan ?? null).toBeNull();
    await page.locator('[data-testid="atlas-undo"]').click();
    await expect
      .poll(
        async () => (await readAtlas(page)).state?.plan?.fingerprint ?? null,
        { timeout: 30_000 },
      )
      .toBe(fingerprintGrid);
    const afterUndo = await readAtlas(page);
    expect(afterUndo.occupancy!).toBeCloseTo(1152 / 1728, 9);
    await expect(
      page.locator('[data-testid="atlas-plan-summary"]'),
    ).toContainText("Sheets: 1");
    await page.locator('[data-testid="atlas-redo"]').click();
    await expect
      .poll(
        async () => (await readAtlas(page)).state?.plan?.fingerprint ?? null,
        { timeout: 30_000 },
      )
      .toBeNull();
    await page.locator('[data-testid="atlas-redo"]').click();
    await expect
      .poll(
        async () => (await readAtlas(page)).state?.plan?.fingerprint ?? null,
        { timeout: 30_000 },
      )
      .toBe(fingerprintMulti);
    await expect(
      page.locator('[data-testid="atlas-plan-summary"]'),
    ).toContainText("Sheets: 2");

    // Exceeded limits: capacity 32x32 cannot hold the hero inflated
    // 36x28 — loud error, no stored plan, sources untouched.
    await page.locator('[data-testid="atlas-max-width"]').fill("32");
    await page.locator('[data-testid="atlas-max-height"]').fill("32");
    await applyOptionsAndRepack(page);
    await expect(page.locator('[data-testid="atlas-status"]')).toContainText(
      "exceeds atlas capacity 32x32",
      { timeout: 30_000 },
    );
    const refused = await readAtlas(page);
    expect(refused.state.plan ?? null).toBeNull();
    expect(refused.state.sources.map((s: any) => s.id)).toEqual([
      "hero",
      "tile",
    ]);
    await expect(
      page.locator('[data-testid="atlas-plan-state"]'),
    ).toContainText("Plan pendiente de recalcular");
    await expect(
      page.locator('[data-testid="atlas-plan-summary"]'),
    ).toHaveCount(0);

    // Invalid options (extrude > padding) are refused the same way.
    await page.locator('[data-testid="atlas-max-width"]').fill("2048");
    await page.locator('[data-testid="atlas-max-height"]').fill("2048");
    await page.locator('[data-testid="atlas-padding"]').fill("0");
    await page.locator('[data-testid="atlas-extrude"]').fill("4");
    await page.locator('[data-testid="atlas-apply-options"]').click();
    await expect(page.locator('[data-testid="atlas-status"]')).toContainText(
      "extrude (4) must not exceed padding (0)",
      { timeout: 30_000 },
    );

    // Restoring the reference options repacks to the same plan
    // fingerprint (deterministic identity; no corruption from failures).
    await page.locator('[data-testid="atlas-padding"]').fill("2");
    await page.locator('[data-testid="atlas-extrude"]').fill("0");
    await applyOptionsAndRepack(page);
    await expect(
      page.locator('[data-testid="atlas-plan-summary"]'),
    ).toContainText("Sheets: 1", { timeout: 30_000 });
    const restored = await readAtlas(page);
    expect(restored.state.plan.fingerprint).toBe(fingerprintRef);
    expect(
      restored.state.plan.sheets.map((s: any) => [s.width, s.height]),
    ).toEqual([[56, 28]]);
    expect(restored.occupancy!).toBeCloseTo(1152 / 1568, 9);
    await expect(
      page.locator('[data-testid="atlas-plan-summary"]'),
    ).toContainText("Occupancy: 73.5%");

    expect(pageErrors, "no page errors in the AC3 journey").toEqual([]);
  });
});
