/**
 * TASK-763 — dibujar un sprite por capas y fotogramas a ventana completa.
 *
 * Drives the real editor over the Rust/WASM engine (own vite port via
 * playwright.task763.config.ts):
 * - AC1: full-window Sprite Studio with a centred, zoomable canvas;
 *   brush, eraser, fill, symmetry, layer opacity and the frame strip.
 *   Changing the zoom scale neither changes pixels nor shifts the
 *   clicked cell (same cell hit at 1×, 2× and 0.5×).
 * - AC2: an 8×8 sprite at 12 FPS with two frames is authored in the
 *   GUI and compared with the sprite-batch CLI (sprite-export /
 *   sprite-batch / sprite-import): pixels, layers, durations, the
 *   exported sidecar JSON and the GUI state after Undo and Redo.
 *   Playback advances at the Rust frame durations (~83 ms at 12 FPS)
 *   and the displayed frame matches the Rust-flattened pixels.
 * - AC3: canvas limits (zero/oversized/negative requests rejected loud
 *   by Rust with no mutation, out-of-bounds fill rejected, edge dab
 *   clipped), pointer capture loss ends the stroke, layer change
 *   retargets painting without touching the other layer, reopening the
 *   studio keeps the document, and New sprite asks before discarding
 *   edits (Cancel keeps document and selection).
 */
import { expect, test, type Page } from "@playwright/test";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { openMenu } from "./helpers/canonical-ui";

const WASM_LOAD_TIMEOUT = 120_000;
const REPO = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "..",
  "..",
);
const SCENE_REL = "scenes/main.scene.json";

const CUSTOM_SCENE = {
  version: "0.1",
  scene_id: "task763-scene",
  name: "Task763 Scene",
  entities: [
    {
      id: "sprite-target",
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
}

async function loadCustomScene(page: Page): Promise<void> {
  await page.evaluate((scene) => {
    (window as any).__editorTest__.load_scene_json(JSON.stringify(scene));
  }, CUSTOM_SCENE);
  await expect(
    page.locator('[data-testid="hierarchy-entity-sprite-target"]'),
  ).toBeVisible({ timeout: 30_000 });
}

async function openSpriteStudio(page: Page): Promise<void> {
  const toolsMenu = await openMenu(page, "tools");
  await toolsMenu.locator('[data-testid="menu-item-sprite-studio"]').click();
  await expect(page.locator('[data-testid="studio-window"]')).toBeVisible({
    timeout: 30_000,
  });
  await expect(page.locator('[data-testid="studio-window"]')).toHaveAttribute(
    "data-studio",
    "sprite",
  );
  await expect(page.locator('[data-testid="sprite-studio-panel"]')).toBeVisible(
    { timeout: 30_000 },
  );
  await expect(page.locator('[data-testid="editor-shell"]')).toBeHidden();
}

/** Read the persisted sprite document through the production bridge. */
async function readSpriteDoc(page: Page): Promise<any> {
  return page.evaluate(() => {
    const raw = (window as any).__editorTest__.get_sprite_studio();
    const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
    return parsed?.state?.document ?? null;
  });
}

async function flattenFrame(page: Page, frame: number): Promise<any> {
  return page.evaluate((f) => {
    const raw = (window as any).__editorTest__.sprite_studio_flatten(f);
    return typeof raw === "string" ? JSON.parse(raw) : raw;
  }, frame);
}

function pixelAt(
  doc: any,
  frame: number,
  layer: number,
  x: number,
  y: number,
): number[] {
  return doc.frames[frame].layers[layer].pixels[y * doc.width + x];
}

function changedPixelIndices(before: any, after: any): number[] {
  const a = before.frames[0].layers[0].pixels;
  const b = after.frames[0].layers[0].pixels;
  const changed: number[] = [];
  for (let i = 0; i < a.length; i++) {
    if (JSON.stringify(a[i]) !== JSON.stringify(b[i])) changed.push(i);
  }
  return changed;
}

async function setColor(page: Page, hex: string): Promise<void> {
  await page.locator('[data-testid="sprite-color"]').evaluate((el, value) => {
    const input = el as HTMLInputElement;
    const setter = Object.getOwnPropertyDescriptor(
      window.HTMLInputElement.prototype,
      "value",
    )?.set;
    setter?.call(input, value);
    input.dispatchEvent(new Event("input", { bubbles: true }));
    input.dispatchEvent(new Event("change", { bubbles: true }));
  }, hex);
}

async function clickCell(page: Page, x: number, y: number): Promise<void> {
  await page.locator(`[data-testid="sprite-cell-${x}-${y}"]`).click();
}

async function cellCenter(
  page: Page,
  x: number,
  y: number,
): Promise<{ x: number; y: number }> {
  const box = await page
    .locator(`[data-testid="sprite-cell-${x}-${y}"]`)
    .boundingBox();
  if (!box) throw new Error(`cell ${x},${y} has no bounding box`);
  return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
}

async function createSprite(
  page: Page,
  w: number,
  h: number,
  fps: number,
): Promise<void> {
  await page.locator('[data-testid="sprite-create-w"]').fill(String(w));
  await page.locator('[data-testid="sprite-create-h"]').fill(String(h));
  await page.locator('[data-testid="sprite-create-fps"]').fill(String(fps));
  await page.locator('[data-testid="sprite-create"]').click();
  await expect
    .poll(async () => (await readSpriteDoc(page))?.width ?? null, {
      timeout: 30_000,
    })
    .toBe(w);
  await expect(page.locator('[data-testid="sprite-cell-0-0"]')).toBeVisible();
}

async function selectLayer(page: Page, modelIndex: number): Promise<void> {
  await page
    .locator(`[data-testid="sprite-layer-${modelIndex}"] > span`)
    .first()
    .click();
  await expect(
    page.locator(`[data-testid="sprite-layer-${modelIndex}"]`),
  ).toHaveAttribute("data-selected", "true");
}

async function downloadSpriteJson(page: Page): Promise<any> {
  const downloadPromise = page.waitForEvent("download", { timeout: 30_000 });
  await page.locator('[data-testid="sprite-export"]').click();
  const download = await downloadPromise;
  expect(download.suggestedFilename()).toBe("sprite.sprite.json");
  const file = await download.path();
  if (!file) throw new Error("download produced no path");
  return JSON.parse(fs.readFileSync(file, "utf8"));
}

async function centerDelta(page: Page): Promise<{ dx: number; dy: number }> {
  const viewport = await page
    .locator('[data-testid="sprite-viewport"]')
    .boundingBox();
  const canvas = await page
    .locator('[data-testid="sprite-canvas"]')
    .boundingBox();
  if (!viewport || !canvas) throw new Error("viewport/canvas not laid out");
  return {
    dx: Math.abs(
      canvas.x + canvas.width / 2 - (viewport.x + viewport.width / 2),
    ),
    dy: Math.abs(
      canvas.y + canvas.height / 2 - (viewport.y + viewport.height / 2),
    ),
  };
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

function cliOk(argv: string[]): any {
  const r = spawnSync(resolveSceneCli(), argv, {
    encoding: "utf8",
    timeout: 60_000,
  });
  const env = parseEnvelope(r.stdout ?? "");
  expect(
    r.status,
    `editor-scene-cli ${argv[0]} exit 0 (stderr: ${(r.stderr ?? "").slice(0, 300)})`,
  ).toBe(0);
  expect(env?.ok, `editor-scene-cli ${argv[0]} envelope ok:true`).toBe(true);
  return env;
}

test.describe("TASK-763 full-window Sprite Studio", () => {
  test("AC1: centred zoom canvas, brush/eraser/fill/symmetry/opacity/frame strip; scale neither changes pixels nor shifts the clicked cell", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await bootEditor(page);
    await loadCustomScene(page);
    await openSpriteStudio(page);

    // Full-window studio through the shared StudioWindow route.
    await expect(page.locator('[data-testid="studio-title"]')).toContainText(
      "Sprite Studio",
    );
    await expect(page.locator('[data-testid="sprite-close"]')).toBeVisible();

    await createSprite(page, 8, 8, 12);
    const created = await readSpriteDoc(page);
    expect(created.width).toBe(8);
    expect(created.height).toBe(8);
    expect(created.fps).toBe(12);
    expect(created.frames[0].duration_ms).toBe(83);

    // Centred at 1× inside the viewport.
    await expect(page.locator('[data-testid="sprite-zoom-level"]')).toHaveText(
      "1×",
    );
    const centered1 = await centerDelta(page);
    expect(
      centered1.dx,
      "canvas centred horizontally at 1×",
    ).toBeLessThanOrEqual(2);
    expect(centered1.dy, "canvas centred vertically at 1×").toBeLessThanOrEqual(
      2,
    );

    // Brush at 1×: paint cell (2,2) red.
    await setColor(page, "#ff0000");
    await clickCell(page, 2, 2);
    await expect
      .poll(async () => pixelAt(await readSpriteDoc(page), 0, 0, 2, 2), {
        timeout: 30_000,
      })
      .toEqual([255, 0, 0, 255]);
    const docAt1x = await readSpriteDoc(page);
    expect(
      changedPixelIndices(
        {
          frames: [{ layers: [{ pixels: new Array(64).fill([0, 0, 0, 0]) }] }],
        },
        docAt1x,
      ),
      "only cell (2,2) painted at 1×",
    ).toEqual([2 * 8 + 2]);

    // Zoom 2×: pixels do not change and the canvas stays centred.
    await page.locator('[data-testid="sprite-zoom-in"]').click();
    await expect(page.locator('[data-testid="sprite-zoom-level"]')).toHaveText(
      "2×",
    );
    expect(
      await readSpriteDoc(page),
      "changing zoom does not change pixels",
    ).toEqual(docAt1x);
    const centered2 = await centerDelta(page);
    expect(
      centered2.dx,
      "canvas centred horizontally at 2×",
    ).toBeLessThanOrEqual(2);
    expect(centered2.dy, "canvas centred vertically at 2×").toBeLessThanOrEqual(
      2,
    );

    // Clicking the same cell at 2× hits the same document cell (2,2).
    await setColor(page, "#0000ff");
    await clickCell(page, 2, 2);
    await expect
      .poll(async () => pixelAt(await readSpriteDoc(page), 0, 0, 2, 2), {
        timeout: 30_000,
      })
      .toEqual([0, 0, 255, 255]);
    const docAt2x = await readSpriteDoc(page);
    expect(
      changedPixelIndices(docAt1x, docAt2x),
      "2× click hit exactly cell (2,2)",
    ).toEqual([2 * 8 + 2]);

    // Zoom 0.5×: same document cells, same cell clicked.
    await page.locator('[data-testid="sprite-zoom-out"]').click();
    await page.locator('[data-testid="sprite-zoom-out"]').click();
    await expect(page.locator('[data-testid="sprite-zoom-level"]')).toHaveText(
      "0.5×",
    );
    expect(
      await readSpriteDoc(page),
      "zooming out does not change pixels",
    ).toEqual(docAt2x);
    const centeredHalf = await centerDelta(page);
    expect(
      centeredHalf.dx,
      "canvas centred horizontally at 0.5×",
    ).toBeLessThanOrEqual(2);
    expect(
      centeredHalf.dy,
      "canvas centred vertically at 0.5×",
    ).toBeLessThanOrEqual(2);
    await setColor(page, "#00ff00");
    await clickCell(page, 2, 2);
    await expect
      .poll(async () => pixelAt(await readSpriteDoc(page), 0, 0, 2, 2), {
        timeout: 30_000,
      })
      .toEqual([0, 255, 0, 255]);
    expect(
      changedPixelIndices(docAt2x, await readSpriteDoc(page)),
      "0.5× click hit exactly cell (2,2)",
    ).toEqual([2 * 8 + 2]);
    await page.locator('[data-testid="sprite-zoom-reset"]').click();
    await expect(page.locator('[data-testid="sprite-zoom-level"]')).toHaveText(
      "1×",
    );

    // Symmetry: Mirror H paints the mirrored cell too.
    await page.locator('[data-testid="sprite-sym-h"]').check();
    await setColor(page, "#ff00ff");
    await clickCell(page, 0, 3);
    await expect
      .poll(async () => pixelAt(await readSpriteDoc(page), 0, 0, 7, 3), {
        timeout: 30_000,
      })
      .toEqual([255, 0, 255, 255]);
    expect(pixelAt(await readSpriteDoc(page), 0, 0, 0, 3)).toEqual([
      255, 0, 255, 255,
    ]);
    await page.locator('[data-testid="sprite-sym-h"]').uncheck();

    // Fill on a second layer: whole blank layer turns yellow.
    await page.locator('[data-testid="sprite-add-layer"]').click();
    await expect
      .poll(async () => (await readSpriteDoc(page)).frames[0].layers.length, {
        timeout: 30_000,
      })
      .toBe(2);
    await selectLayer(page, 1);
    await page.locator('[data-testid="sprite-tool-fill"]').click();
    await setColor(page, "#ffff00");
    await clickCell(page, 4, 4);
    await expect
      .poll(async () => pixelAt(await readSpriteDoc(page), 0, 1, 0, 0), {
        timeout: 30_000,
      })
      .toEqual([255, 255, 0, 255]);
    expect(pixelAt(await readSpriteDoc(page), 0, 1, 7, 7)).toEqual([
      255, 255, 0, 255,
    ]);
    expect(
      pixelAt(await readSpriteDoc(page), 0, 0, 2, 2),
      "fill on layer 1 leaves layer 0 untouched",
    ).toEqual([0, 255, 0, 255]);

    // Eraser removes one cell from the filled top layer.
    await page.locator('[data-testid="sprite-tool-eraser"]').click();
    await clickCell(page, 4, 4);
    await expect
      .poll(async () => pixelAt(await readSpriteDoc(page), 0, 1, 4, 4), {
        timeout: 30_000,
      })
      .toEqual([0, 0, 0, 0]);
    expect(pixelAt(await readSpriteDoc(page), 0, 1, 3, 3)).toEqual([
      255, 255, 0, 255,
    ]);

    // Layer opacity: Home → 0 hides the layer from the Rust
    // composition (canvas cell renders transparent); End → 255 shows
    // it again (yellow over the transparent bottom layer).
    const opacitySlider = page.locator(
      '[data-testid="sprite-layer-opacity-1"]',
    );
    await opacitySlider.focus();
    await opacitySlider.press("Home");
    await expect
      .poll(
        async () => (await readSpriteDoc(page)).frames[0].layers[1].opacity,
        {
          timeout: 30_000,
        },
      )
      .toBe(0);
    await expect
      .poll(async () => (await flattenFrame(page, 0)).pixels[3 * 8 + 3], {
        timeout: 30_000,
      })
      .toEqual([0, 0, 0, 0]);
    await expect(page.locator('[data-testid="sprite-cell-3-3"]')).toHaveCSS(
      "background-color",
      "rgba(0, 0, 0, 0)",
    );
    await opacitySlider.press("End");
    await expect
      .poll(
        async () => (await readSpriteDoc(page)).frames[0].layers[1].opacity,
        {
          timeout: 30_000,
        },
      )
      .toBe(255);
    await expect
      .poll(async () => (await flattenFrame(page, 0)).pixels[3 * 8 + 3], {
        timeout: 30_000,
      })
      .toEqual([255, 255, 0, 255]);
    await expect(page.locator('[data-testid="sprite-cell-3-3"]')).toHaveCSS(
      "background-color",
      "rgb(255, 255, 0)",
    );

    // Frame strip: frame 0 thumbnail carries the Rust-flattened pixels.
    await expect(
      page.locator('[data-testid="sprite-frame-0"]'),
    ).toHaveAttribute("data-frame-duration", "83");
    await expect(page.locator('[data-testid="sprite-frame-0"]')).toContainText(
      "83ms",
    );
    await expect
      .poll(async () =>
        page.evaluate(() => {
          const canvas = document.querySelector(
            '[data-testid="sprite-frame-0"] canvas',
          ) as HTMLCanvasElement | null;
          const ctx = canvas?.getContext("2d");
          if (!ctx) return null;
          return {
            top: Array.from(ctx.getImageData(3, 3, 1, 1).data),
            erased: Array.from(ctx.getImageData(4, 4, 1, 1).data),
          };
        }),
      )
      .toEqual({ top: [255, 255, 0, 255], erased: [0, 0, 0, 0] });
    await expect(
      page.locator('[data-testid="sprite-current-frame"]'),
    ).toHaveAttribute("data-frame", "0");
    await expect(
      page.locator('[data-testid="sprite-current-frame"]'),
    ).toHaveAttribute("data-frame-count", "1");

    // Add a frame: it starts at the 12 FPS duration (83 ms) and joins the strip.
    await page.locator('[data-testid="sprite-add-frame"]').click();
    await expect
      .poll(async () => (await readSpriteDoc(page)).frames.length, {
        timeout: 30_000,
      })
      .toBe(2);
    const withTwoFrames = await readSpriteDoc(page);
    expect(withTwoFrames.frames[1].duration_ms).toBe(83);
    await expect(page.locator('[data-testid="sprite-frame-1"]')).toBeVisible();
    await expect(page.locator('[data-testid="sprite-frame-1"]')).toContainText(
      "83ms",
    );
    await page.locator('[data-testid="sprite-frame-1"]').click();
    await expect(
      page.locator('[data-testid="sprite-current-frame"]'),
    ).toHaveAttribute("data-frame", "1");
    await expect(page.locator('[data-testid="sprite-cell-2-2"]')).toHaveCSS(
      "background-color",
      "rgba(0, 0, 0, 0)",
    );
    await expect(
      page.locator('[data-testid="sprite-frame-1"] canvas'),
    ).toBeVisible();

    expect(pageErrors, "no page errors in the AC1 journey").toEqual([]);
  });

  test("AC2: 8×8 @ 12 FPS with two frames in GUI and sprite batch; pixels, layers, durations, exported JSON and Undo/Redo match", async ({
    page,
  }) => {
    test.setTimeout(360_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));
    const cliDir = fs.mkdtempSync(path.join(os.tmpdir(), "t763-cli-"));

    await bootEditor(page);
    await loadCustomScene(page);
    await openSpriteStudio(page);
    await createSprite(page, 8, 8, 12);

    // Frame 0: layer 0 red (1,1); layer 1 green (2,2).
    await setColor(page, "#ff0000");
    await clickCell(page, 1, 1);
    await expect
      .poll(async () => pixelAt(await readSpriteDoc(page), 0, 0, 1, 1), {
        timeout: 30_000,
      })
      .toEqual([255, 0, 0, 255]);
    await page.locator('[data-testid="sprite-add-layer"]').click();
    await expect
      .poll(async () => (await readSpriteDoc(page)).frames[0].layers.length, {
        timeout: 30_000,
      })
      .toBe(2);
    await selectLayer(page, 1);
    await setColor(page, "#00ff00");
    await clickCell(page, 2, 2);
    await expect
      .poll(async () => pixelAt(await readSpriteDoc(page), 0, 1, 2, 2), {
        timeout: 30_000,
      })
      .toEqual([0, 255, 0, 255]);

    // Add frame 1 (default 83 ms): layer 0 blue (3,3); layer 1 yellow (4,4).
    await page.locator('[data-testid="sprite-add-frame"]').click();
    await expect
      .poll(async () => (await readSpriteDoc(page)).frames.length, {
        timeout: 30_000,
      })
      .toBe(2);
    await page.locator('[data-testid="sprite-frame-1"]').click();
    await expect(
      page.locator('[data-testid="sprite-current-frame"]'),
    ).toHaveAttribute("data-frame", "1");
    await setColor(page, "#0000ff");
    await clickCell(page, 3, 3);
    await expect
      .poll(async () => pixelAt(await readSpriteDoc(page), 1, 0, 3, 3), {
        timeout: 30_000,
      })
      .toEqual([0, 0, 255, 255]);
    await page.locator('[data-testid="sprite-add-layer"]').click();
    await expect
      .poll(async () => (await readSpriteDoc(page)).frames[1].layers.length, {
        timeout: 30_000,
      })
      .toBe(2);
    await selectLayer(page, 1);
    await setColor(page, "#ffff00");
    await clickCell(page, 4, 4);
    await expect
      .poll(async () => pixelAt(await readSpriteDoc(page), 1, 1, 4, 4), {
        timeout: 30_000,
      })
      .toEqual([255, 255, 0, 255]);

    // Durations: both frames end at 83 ms (12 FPS) through the
    // current-frame duration control.
    await page.locator('[data-testid="sprite-frame-1"]').click();
    await page
      .locator('[data-testid="sprite-frame-duration-current"]')
      .fill("125");
    await page.locator('[data-testid="sprite-frame-duration-apply"]').click();
    await expect
      .poll(async () => (await readSpriteDoc(page)).frames[1].duration_ms, {
        timeout: 30_000,
      })
      .toBe(125);
    await page
      .locator('[data-testid="sprite-frame-duration-current"]')
      .fill("83");
    await page.locator('[data-testid="sprite-frame-duration-apply"]').click();
    await expect
      .poll(async () => (await readSpriteDoc(page)).frames[1].duration_ms, {
        timeout: 30_000,
      })
      .toBe(83);
    await page.locator('[data-testid="sprite-frame-0"]').click();
    await page
      .locator('[data-testid="sprite-frame-duration-current"]')
      .fill("83");
    await page.locator('[data-testid="sprite-frame-duration-apply"]').click();
    await expect
      .poll(async () => (await readSpriteDoc(page)).frames[0].duration_ms, {
        timeout: 30_000,
      })
      .toBe(83);

    const docBeforePlay = await readSpriteDoc(page);
    expect(docBeforePlay.width).toBe(8);
    expect(docBeforePlay.height).toBe(8);
    expect(docBeforePlay.fps).toBe(12);
    expect(docBeforePlay.frames.map((f: any) => f.duration_ms)).toEqual([
      83, 83,
    ]);
    expect(
      docBeforePlay.frames.map((f: any) => f.layers.map((l: any) => l.name)),
    ).toEqual([
      ["Layer 1", "Layer 2"],
      ["Layer 1", "Layer 2"],
    ]);

    // Playback: two frames at 12 FPS. Rust durations drive the timer
    // (~83 ms/frame); the displayed pixels match the Rust flatten of
    // the frame shown at each sample.
    await expect(page.locator('[data-testid="sprite-play"]')).toBeEnabled();
    await page.locator('[data-testid="sprite-play"]').click();
    const samples: Array<{ t: number; frame: number; bg: string }> =
      await page.evaluate(async () => {
        const readout = () =>
          document.querySelector('[data-testid="sprite-current-frame"]');
        const frameOf = () =>
          Number(readout()?.getAttribute("data-frame") ?? -1);
        const bgOf = () => {
          const cell = document.querySelector(
            '[data-testid="sprite-cell-1-1"]',
          );
          return cell ? getComputedStyle(cell).backgroundColor : "";
        };
        const out: Array<{ t: number; frame: number; bg: string }> = [];
        let last = frameOf();
        out.push({ t: performance.now(), frame: last, bg: bgOf() });
        const start = performance.now();
        await new Promise<void>((resolve) => {
          const tick = () => {
            const now = performance.now();
            const cur = frameOf();
            if (cur !== last) {
              last = cur;
              out.push({ t: now, frame: cur, bg: bgOf() });
            }
            if (now - start >= 650) resolve();
            else requestAnimationFrame(tick);
          };
          requestAnimationFrame(tick);
        });
        return out;
      });
    await page.locator('[data-testid="sprite-play"]').click();
    await expect(page.locator('[data-testid="sprite-play"]')).toHaveAttribute(
      "aria-pressed",
      "false",
    );
    const transitions = samples.slice(1);
    expect(
      transitions.length,
      `12 FPS playback advanced several times in 650 ms (samples: ${JSON.stringify(samples)})`,
    ).toBeGreaterThanOrEqual(4);
    expect(transitions.length).toBeLessThanOrEqual(12);
    const gaps = transitions.map((s, i) => s.t - samples[i].t);
    const meanGap = gaps.reduce((a, b) => a + b, 0) / gaps.length;
    expect(
      meanGap,
      `mean frame gap close to 83 ms at 12 FPS (gaps: ${gaps.join(",")})`,
    ).toBeGreaterThanOrEqual(55);
    expect(meanGap).toBeLessThanOrEqual(150);
    const seen = new Set(samples.map((s) => s.frame));
    expect(seen.has(0), "playback displayed frame 0").toBe(true);
    expect(seen.has(1), "playback displayed frame 1").toBe(true);
    for (const s of samples) {
      if (s.frame === 0) {
        expect(
          s.bg,
          "frame 0 displays the red pixel at (1,1) from Rust flatten",
        ).toBe("rgb(255, 0, 0)");
      } else {
        expect(
          s.bg,
          "frame 1 displays the transparent (1,1) from Rust flatten",
        ).toBe("rgba(0, 0, 0, 0)");
      }
    }
    const flat0 = await flattenFrame(page, 0);
    const flat1 = await flattenFrame(page, 1);
    expect(flat0.pixels[1 * 8 + 1]).toEqual([255, 0, 0, 255]);
    expect(flat0.pixels[2 * 8 + 2]).toEqual([0, 255, 0, 255]);
    expect(flat1.pixels[3 * 8 + 3]).toEqual([0, 0, 255, 255]);
    expect(flat1.pixels[4 * 8 + 4]).toEqual([255, 255, 0, 255]);
    expect(flat1.pixels[1 * 8 + 1]).toEqual([0, 0, 0, 0]);

    // GUI export = the Rust document JSON.
    await page.locator('[data-testid="sprite-frame-0"]').click();
    const guiBefore = await downloadSpriteJson(page);
    expect(guiBefore).toEqual(await readSpriteDoc(page));

    // Sprite batch CLI on the GUI-exported sidecar: flip every frame
    // horizontally (--all), the import/export pair roundtrips exactly.
    const spriteFile = path.join(cliDir, "hero.sprite.json");
    fs.writeFileSync(spriteFile, JSON.stringify(guiBefore, null, 2) + "\n");
    const batchEnv = cliOk([
      "sprite-batch",
      "--sprite",
      spriteFile,
      "--op",
      "flip-h",
      "--all",
    ]);
    expect(batchEnv.command).toBe("sprite-batch");
    expect(batchEnv.frames).toBe(2);
    const batchDoc = JSON.parse(fs.readFileSync(spriteFile, "utf8"));
    expect(batchDoc).not.toEqual(guiBefore);
    expect(batchDoc.width).toBe(8);
    expect(batchDoc.frames.map((f: any) => f.duration_ms)).toEqual([83, 83]);
    expect(
      batchDoc.frames.map((f: any) => f.layers.map((l: any) => l.name)),
    ).toEqual([
      ["Layer 1", "Layer 2"],
      ["Layer 1", "Layer 2"],
    ]);
    expect(pixelAt(batchDoc, 0, 0, 6, 1)).toEqual([255, 0, 0, 255]);
    expect(pixelAt(batchDoc, 0, 1, 5, 2)).toEqual([0, 255, 0, 255]);
    expect(pixelAt(batchDoc, 1, 0, 4, 3)).toEqual([0, 0, 255, 255]);
    expect(pixelAt(batchDoc, 1, 1, 3, 4)).toEqual([255, 255, 0, 255]);

    // CLI export/import pair from the batch-mutated sidecar.
    const sheetPng = path.join(cliDir, "hero.png");
    const sheetSidecar = path.join(cliDir, "hero.sprite.json");
    const exported = cliOk([
      "sprite-export",
      "--from",
      spriteFile,
      "--png-out",
      sheetPng,
      "--sidecar-out",
      sheetSidecar,
    ]);
    expect(exported.command).toBe("sprite-export");
    expect(exported.sheet_width).toBe(16);
    expect(exported.sheet_height).toBe(8);
    expect(exported.cols).toBe(2);
    expect(exported.rows).toBe(1);
    expect(exported.frames).toBe(2);
    const reimportedPath = path.join(cliDir, "reimported.sprite.json");
    cliOk([
      "sprite-import",
      "--png",
      sheetPng,
      "--sidecar",
      sheetSidecar,
      "--out",
      reimportedPath,
    ]);
    expect(JSON.parse(fs.readFileSync(reimportedPath, "utf8"))).toEqual(
      batchDoc,
    );

    // Same flip through the GUI on both frames, then export.
    await page.locator('[data-testid="sprite-frame-0"]').click();
    await page.locator('[data-testid="sprite-flip-h"]').click();
    await expect
      .poll(async () => pixelAt(await readSpriteDoc(page), 0, 0, 6, 1), {
        timeout: 30_000,
      })
      .toEqual([255, 0, 0, 255]);
    await page.locator('[data-testid="sprite-frame-1"]').click();
    await page.locator('[data-testid="sprite-flip-h"]').click();
    await expect
      .poll(async () => pixelAt(await readSpriteDoc(page), 1, 0, 4, 3), {
        timeout: 30_000,
      })
      .toEqual([0, 0, 255, 255]);
    const guiFlipped = await downloadSpriteJson(page);
    expect(guiFlipped).not.toEqual(guiBefore);
    expect(
      guiFlipped,
      "GUI flip over both frames equals the sprite-batch CLI document (pixels, layers, durations, exported JSON)",
    ).toEqual(batchDoc);

    // Undo twice: GUI returns to the pre-flip document, byte-equal to
    // the original exported sidecar (also the batch source).
    await page.locator('[data-testid="sprite-undo"]').click();
    await expect
      .poll(async () => pixelAt(await readSpriteDoc(page), 1, 0, 3, 3), {
        timeout: 30_000,
      })
      .toEqual([0, 0, 255, 255]);
    await page.locator('[data-testid="sprite-undo"]').click();
    await expect
      .poll(async () => pixelAt(await readSpriteDoc(page), 0, 0, 1, 1), {
        timeout: 30_000,
      })
      .toEqual([255, 0, 0, 255]);
    const guiUndone = await downloadSpriteJson(page);
    expect(guiUndone, "Undo restores the pre-flip exported JSON").toEqual(
      guiBefore,
    );

    // Redo twice: GUI returns to the flipped document matching the CLI batch.
    await page.locator('[data-testid="sprite-redo"]').click();
    await expect
      .poll(async () => pixelAt(await readSpriteDoc(page), 0, 0, 6, 1), {
        timeout: 30_000,
      })
      .toEqual([255, 0, 0, 255]);
    await page.locator('[data-testid="sprite-redo"]').click();
    await expect
      .poll(async () => pixelAt(await readSpriteDoc(page), 1, 0, 4, 3), {
        timeout: 30_000,
      })
      .toEqual([0, 0, 255, 255]);
    const guiRedone = await downloadSpriteJson(page);
    expect(
      guiRedone,
      "Redo restores the flipped JSON matching the CLI batch",
    ).toEqual(batchDoc);

    expect(pageErrors, "no page errors in the AC2 journey").toEqual([]);
  });

  test("AC3: canvas limits, pointer capture loss, layer change, reopen and New sprite guard", async ({
    page,
  }) => {
    test.setTimeout(360_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await bootEditor(page);
    await loadCustomScene(page);
    await openSpriteStudio(page);

    // Canvas limits: the Rust bridge rejects zero, absurd and negative
    // requests loud and creates nothing.
    const zero = await page.evaluate(() =>
      JSON.parse((window as any).__editorTest__.sprite_studio_create(0, 0, 12)),
    );
    expect(zero.ok).toBe(false);
    expect(zero.error).toContain("must be positive");
    const tooBig = await page.evaluate(() =>
      JSON.parse(
        (window as any).__editorTest__.sprite_studio_create(300, 300, 12),
      ),
    );
    expect(tooBig.ok).toBe(false);
    expect(tooBig.error).toContain("exceeds the studio limit");
    const tooMany = await page.evaluate(() =>
      JSON.parse(
        (window as any).__editorTest__.sprite_studio_create(200, 128, 12),
      ),
    );
    expect(tooMany.ok).toBe(false);
    expect(tooMany.error).toContain("exceeds the studio limit");
    const negative = await page.evaluate(() =>
      JSON.parse(
        (window as any).__editorTest__.sprite_studio_create(-1, 8, 12),
      ),
    );
    expect(negative.ok).toBe(false);
    expect(String(negative.error ?? "").length).toBeGreaterThan(0);
    expect(
      await readSpriteDoc(page),
      "rejected creates left no document",
    ).toBeNull();

    // GUI create 8×8 @ 12 FPS; invalid GUI requests are loud and harmless.
    await createSprite(page, 8, 8, 12);
    await page.locator('[data-testid="sprite-create-w"]').fill("0");
    await page.locator('[data-testid="sprite-create"]').click();
    await expect(page.locator('[data-testid="sprite-status"]')).toContainText(
      "must be positive",
    );
    await page.locator('[data-testid="sprite-create-w"]').fill("300");
    await page.locator('[data-testid="sprite-create-h"]').fill("300");
    await page.locator('[data-testid="sprite-create"]').click();
    await expect(page.locator('[data-testid="sprite-status"]')).toContainText(
      "exceeds the studio limit",
    );
    expect(
      (await readSpriteDoc(page)).width,
      "invalid creates keep the existing 8×8 document",
    ).toBe(8);

    // Edge dab with a 3×3 brush at (0,0) is clipped to the 2×2 corner:
    // no out-of-canvas writes.
    await page.locator('[data-testid="sprite-brush-size"]').selectOption("3");
    await setColor(page, "#ff0000");
    await clickCell(page, 0, 0);
    await expect
      .poll(async () => pixelAt(await readSpriteDoc(page), 0, 0, 0, 0), {
        timeout: 30_000,
      })
      .toEqual([255, 0, 0, 255]);
    const cornerDoc = await readSpriteDoc(page);
    const paintedIndices = cornerDoc.frames[0].layers[0].pixels
      .map((p: number[], i: number) => (p[3] !== 0 ? i : -1))
      .filter((i: number) => i >= 0);
    expect(
      paintedIndices,
      "3×3 dab at the (0,0) corner clips to (0,0),(1,0),(0,1),(1,1)",
    ).toEqual([0, 1, 8, 9]);
    await page.locator('[data-testid="sprite-brush-size"]').selectOption("1");

    // Out-of-bounds fill is rejected by Rust; an off-canvas dab clips
    // to a no-op, leaving every pixel untouched.
    const oobFill = await page.evaluate(() =>
      JSON.parse(
        (window as any).__editorTest__.sprite_studio_fill(
          0,
          0,
          8,
          0,
          0,
          255,
          0,
          255,
          0,
        ),
      ),
    );
    expect(oobFill.ok).toBe(false);
    expect(oobFill.error).toContain("outside canvas");
    const beforeOob = await readSpriteDoc(page);
    const oobPaint = await page.evaluate(() =>
      JSON.parse(
        (window as any).__editorTest__.sprite_studio_paint(
          0,
          0,
          -4,
          -4,
          0,
          255,
          0,
          255,
          1,
          "square",
          false,
          false,
        ),
      ),
    );
    expect(oobPaint.ok).toBe(true);
    expect(
      await readSpriteDoc(page),
      "off-canvas dab changed no pixel",
    ).toEqual(beforeOob);

    // Pointer captured, dragged outside the canvas: the captured moves
    // outside bounds paint nothing; the stroke still ends on release.
    const canvasBox = await page
      .locator('[data-testid="sprite-canvas"]')
      .boundingBox();
    if (!canvasBox) throw new Error("canvas has no bounding box");
    await setColor(page, "#00ffff");
    const c50 = await cellCenter(page, 5, 0);
    await page.mouse.move(c50.x, c50.y);
    await page.mouse.down();
    await page.mouse.move(canvasBox.x + canvasBox.width + 90, canvasBox.y + 10);
    await page.mouse.move(canvasBox.x + canvasBox.width / 2, canvasBox.y - 50);
    await page.mouse.up();
    await expect
      .poll(async () => pixelAt(await readSpriteDoc(page), 0, 0, 5, 0), {
        timeout: 30_000,
      })
      .toEqual([0, 255, 255, 255]);
    expect(
      pixelAt(await readSpriteDoc(page), 0, 0, 6, 0),
      "dragging outside the canvas painted nothing beyond (5,0)",
    ).toEqual([0, 0, 0, 0]);

    // Pointer capture loss: while the button is still down the canvas
    // loses capture; further pointer movement must not paint.
    await page.evaluate(() => {
      const el = document.querySelector('[data-testid="sprite-canvas"]');
      el?.addEventListener(
        "pointerdown",
        (e) => {
          (window as any).__task763PointerId = (e as PointerEvent).pointerId;
        },
        { once: true, capture: true },
      );
    });
    const c55 = await cellCenter(page, 5, 5);
    const c65 = await cellCenter(page, 6, 5);
    const c25 = await cellCenter(page, 2, 5);
    await page.mouse.move(c55.x, c55.y);
    await page.mouse.down();
    await page.mouse.move(c65.x, c65.y);
    // TASK-820 buffered stroke: mid-stroke the Rust preview shows
    // the dab on the canvas while the persisted document is still
    // untouched; confirming happens once, on release.
    await expect
      .poll(() =>
        page.evaluate(() => {
          const el = document.querySelector(
            '[data-testid="sprite-cell-6-5"]',
          );
          return el?.style.background ?? "";
        }),
      )
      .toContain("0, 255, 255");
    expect(
      pixelAt(await readSpriteDoc(page), 0, 0, 6, 5),
      "buffered dab is not committed mid-stroke",
    ).toEqual([0, 0, 0, 0]);
    await expect
      .poll(() =>
        page.evaluate(() => {
          const el = document.querySelector('[data-testid="sprite-canvas"]');
          const pid = (window as any).__task763PointerId;
          return el?.hasPointerCapture(pid) ?? false;
        }),
      )
      .toBe(true);
    await page.evaluate(() => {
      const el = document.querySelector('[data-testid="sprite-canvas"]');
      const pid = (window as any).__task763PointerId;
      el?.releasePointerCapture(pid);
    });
    await expect
      .poll(() =>
        page.evaluate(() => {
          const el = document.querySelector('[data-testid="sprite-canvas"]');
          const pid = (window as any).__task763PointerId;
          return el?.hasPointerCapture(pid) ?? false;
        }),
      )
      .toBe(false);
    await page.mouse.move(c25.x, c25.y);
    await page.waitForTimeout(100);
    expect(
      pixelAt(await readSpriteDoc(page), 0, 0, 2, 5),
      "after pointer capture loss the stroke is ended: moving over (2,5) paints nothing",
    ).toEqual([0, 0, 0, 0]);
    await page.mouse.up();
    expect(
      pixelAt(await readSpriteDoc(page), 0, 0, 6, 5),
      "capture loss cancelled the whole buffered stroke",
    ).toEqual([0, 0, 0, 0]);
    await expect(page.locator('[data-testid="sprite-status"]')).toHaveCount(0);

    // Layer change retargets painting: layer 0 and layer 1 stay independent.
    await page.locator('[data-testid="sprite-add-layer"]').click();
    await expect
      .poll(async () => (await readSpriteDoc(page)).frames[0].layers.length, {
        timeout: 30_000,
      })
      .toBe(2);
    await selectLayer(page, 0);
    await setColor(page, "#ff0000");
    await clickCell(page, 3, 6);
    await expect
      .poll(async () => pixelAt(await readSpriteDoc(page), 0, 0, 3, 6), {
        timeout: 30_000,
      })
      .toEqual([255, 0, 0, 255]);
    await selectLayer(page, 1);
    await setColor(page, "#0000ff");
    await clickCell(page, 3, 6);
    await expect
      .poll(async () => pixelAt(await readSpriteDoc(page), 0, 1, 3, 6), {
        timeout: 30_000,
      })
      .toEqual([0, 0, 255, 255]);
    const layered = await readSpriteDoc(page);
    expect(
      pixelAt(layered, 0, 0, 3, 6),
      "painting on layer 1 kept layer 0's pixel",
    ).toEqual([255, 0, 0, 255]);
    const flatLayer = await flattenFrame(page, 0);
    expect(
      flatLayer.pixels[6 * 8 + 3],
      "top layer blue covers layer 0 red in the Rust composition",
    ).toEqual([0, 0, 255, 255]);
    await selectLayer(page, 0);
    await setColor(page, "#00ff00");
    await clickCell(page, 4, 6);
    await expect
      .poll(async () => pixelAt(await readSpriteDoc(page), 0, 0, 4, 6), {
        timeout: 30_000,
      })
      .toEqual([0, 255, 0, 255]);
    expect(
      pixelAt(await readSpriteDoc(page), 0, 1, 4, 6),
      "painting back on layer 0 left layer 1 untouched",
    ).toEqual([0, 0, 0, 0]);

    // Reopen: Volver + menu entry keeps the document, pixels and layers.
    const docBeforeLeave = await readSpriteDoc(page);
    await page.locator('[data-testid="studio-back"]').click();
    await expect(page.locator('[data-testid="studio-window"]')).toHaveCount(0);
    await expect(page.locator('[data-testid="editor-shell"]')).toBeVisible();
    await openSpriteStudio(page);
    expect(
      await readSpriteDoc(page),
      "reopening the studio keeps the persisted Rust document",
    ).toEqual(docBeforeLeave);
    await expect(page.locator('[data-testid="sprite-zoom-level"]')).toHaveText(
      "1×",
    );
    await expect(page.locator('[data-testid="sprite-cell-3-6"]')).toHaveCSS(
      "background-color",
      "rgb(0, 0, 255)",
    );
    await expect(page.locator('[data-testid="sprite-cell-4-6"]')).toHaveCSS(
      "background-color",
      "rgb(0, 255, 0)",
    );
    await expect(page.locator('[data-testid="sprite-layer-0"]')).toBeVisible();
    await expect(page.locator('[data-testid="sprite-layer-1"]')).toBeVisible();
    await selectLayer(page, 1);

    // Protect changes before New sprite: Cancel keeps the document,
    // its pixels, layers and the current layer selection.
    await page.locator('[data-testid="sprite-create-w"]').fill("4");
    await page.locator('[data-testid="sprite-create-h"]').fill("4");
    await page.locator('[data-testid="sprite-create"]').click();
    await expect(page.locator('[data-testid="confirm-dialog"]')).toBeVisible({
      timeout: 10_000,
    });
    await expect(page.locator('[data-testid="confirm-dialog"]')).toContainText(
      "Reemplazar el sprite actual",
    );
    await page.locator('[data-testid="confirm-dialog-cancel-btn"]').click();
    await expect(page.locator('[data-testid="confirm-dialog"]')).toHaveCount(0);
    expect(
      await readSpriteDoc(page),
      "Cancel keeps the edited sprite document",
    ).toEqual(docBeforeLeave);
    await expect(
      page.locator('[data-testid="sprite-layer-1"]'),
    ).toHaveAttribute("data-selected", "true");
    await expect(page.locator('[data-testid="sprite-cell-3-6"]')).toHaveCSS(
      "background-color",
      "rgb(0, 0, 255)",
    );

    // Confirm replaces it with a fresh blank 4×4 document.
    await page.locator('[data-testid="sprite-create"]').click();
    await expect(page.locator('[data-testid="confirm-dialog"]')).toBeVisible();
    await page.locator('[data-testid="confirm-dialog-confirm-btn"]').click();
    await expect(page.locator('[data-testid="confirm-dialog"]')).toHaveCount(0);
    await expect
      .poll(async () => (await readSpriteDoc(page))?.width ?? null, {
        timeout: 30_000,
      })
      .toBe(4);
    const fresh = await readSpriteDoc(page);
    expect(fresh.height).toBe(4);
    expect(fresh.frames.length).toBe(1);
    expect(fresh.frames[0].layers.length).toBe(1);
    expect(
      fresh.frames[0].layers[0].pixels.every((p: number[]) => p[3] === 0),
      "new sprite starts blank",
    ).toBe(true);

    expect(pageErrors, "no page errors in the AC3 journey").toEqual([]);
  });
});
