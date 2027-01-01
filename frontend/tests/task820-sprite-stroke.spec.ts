/**
 * TASK-820 — Studio E2-01: pintar y regenerar un sprite en
 * Sprite y Atlas (GUI web witness over the Rust/WASM engine).
 *
 * - AC2: a buffered stroke previews in Rust without touching the
 *   persisted document; cancelling (capture loss) creates none;
 *   confirming commits ONE undoable operation — one Undo reverts
 *   the whole stroke, Redo replays it, frame/layer selection and
 *   the other frame survive.
 * - AC1/REF-ASE-01/UI-T08 (web leg): painting on the second
 *   frame's retouch layer and toggling its visibility updates
 *   the Rust flatten (canvas + thumbnails) with frame 1 intact;
 *   a stroke dragged outside the canvas never leaks into the
 *   neighbouring frame.
 * - UI-T06/REF-ASE-02: a fast drag paints eleven continuous
 *   pixels; at 8x zoom a click paints exactly cell (3,4).
 * - UI-T05/REF-ASE-13/REF-ASE-06: palette swatches arm the
 *   pencil with an active border; the eyedropper picks the exact
 *   RGB and re-arms the pencil; duplicate + move layer persist
 *   across reopen.
 * - AC4 (web leg): hide the retouch layer, erase its pixel,
 *   undo — the retouch pixel returns and the base layer is exact.
 *
 * The native Bevy window leg (studio_ui.rs cell editor) is out
 * of this task's reserve (TASK-818 lane) and stays NOT_RUN; the
 * file-level regenerate leg runs in
 * `crates/editor-application/tests/sprite_regenerate_820.rs`.
 */
import { expect, test, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { openMenu } from "./helpers/canonical-ui";

const WASM_LOAD_TIMEOUT = 120_000;

function customScene(withSprite = false): any {
  const scene: any = {
    version: "0.1",
    scene_id: "task820-scene",
    name: "Task820 Scene",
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
  if (withSprite) {
    const clear4 = Array.from({ length: 16 }, () => [0, 0, 0, 0]);
    scene.sprite_studio = {
      document: {
        format_version: 1,
        width: 4,
        height: 4,
        fps: 12,
        palette: [
          [255, 0, 0],
          [0, 255, 0],
        ],
        frames: [
          {
            duration_ms: 83,
            layers: [{ name: "Layer 1", visible: true, opacity: 255, pixels: clear4 }],
          },
        ],
        tags: [],
        slices: [],
      },
    };
  }
  return scene;
}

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

async function loadCustomScene(page: Page, withSprite = false): Promise<void> {
  await page.evaluate((scene) => {
    (window as any).__editorTest__.load_scene_json(JSON.stringify(scene));
  }, customScene(withSprite));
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
  await expect(page.locator('[data-testid="sprite-studio-panel"]')).toBeVisible({
    timeout: 30_000,
  });
}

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

function pixelAt(doc: any, frame: number, layer: number, x: number, y: number): number[] {
  return doc.frames[frame].layers[layer].pixels[y * doc.width + x];
}

function flatAt(flat: any, x: number, y: number): number[] {
  return flat.pixels[y * flat.width + x];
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

async function cellCenter(page: Page, x: number, y: number): Promise<{ x: number; y: number }> {
  const cell = page.locator(`[data-testid="sprite-cell-${x}-${y}"]`);
  await cell.scrollIntoViewIfNeeded();
  const box = await cell.boundingBox();
  if (!box) throw new Error(`cell ${x},${y} has no bounding box`);
  return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
}

async function clickCell(page: Page, x: number, y: number): Promise<void> {
  await page.locator(`[data-testid="sprite-cell-${x}-${y}"]`).click();
}

async function createSprite(page: Page, w: number, h: number, fps: number): Promise<void> {
  await page.locator('[data-testid="sprite-create-w"]').fill(String(w));
  await page.locator('[data-testid="sprite-create-h"]').fill(String(h));
  await page.locator('[data-testid="sprite-create-fps"]').fill(String(fps));
  await page.locator('[data-testid="sprite-create"]').click();
  await expect
    .poll(async () => (await readSpriteDoc(page))?.width ?? null, { timeout: 30_000 })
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

async function dragCells(
  page: Page,
  from: [number, number],
  to: [number, number],
): Promise<void> {
  const a = await cellCenter(page, from[0], from[1]);
  const b = await cellCenter(page, to[0], to[1]);
  await page.mouse.move(a.x, a.y);
  await page.mouse.down();
  await page.mouse.move(b.x, b.y);
  await page.mouse.up();
}

test.describe("TASK-820 Sprite y Atlas stroke witness", () => {
  test("AC2: cancel creates nothing; confirm is one operation for undo/redo", async ({ page }) => {
    test.setTimeout(300_000);
    await bootEditor(page);
    await loadCustomScene(page);
    await openSpriteStudio(page);
    await createSprite(page, 8, 8, 12);

    await page.locator('[data-testid="sprite-add-layer"]').click();
    await expect
      .poll(async () => (await readSpriteDoc(page))?.frames[0].layers.length)
      .toBe(2);
    await selectLayer(page, 1);
    await setColor(page, "#ff0000");
    const beforeStroke = await readSpriteDoc(page);

    // Cancel: drag, lose pointer capture mid-stroke (the
    // lostpointercapture cancellation path), release — identical.
    await page.evaluate(() => {
      const el = document.querySelector('[data-testid="sprite-canvas"]');
      el?.addEventListener(
        "pointerdown",
        (e) => {
          (window as any).__task820PointerId = (e as PointerEvent).pointerId;
        },
        { once: true, capture: true },
      );
    });
    const a = await cellCenter(page, 4, 4);
    const b = await cellCenter(page, 6, 4);
    await page.mouse.move(a.x, a.y);
    await page.mouse.down();
    await page.mouse.move(b.x, b.y);
    const pid = await page.evaluate(
      () => (window as any).__task820PointerId as number,
    );
    await page.evaluate((id) => {
      document
        .querySelector('[data-testid="sprite-canvas"]')
        ?.releasePointerCapture(id);
    }, pid);
    await page.mouse.move(a.x, a.y);
    await page.mouse.up();
    await page.waitForTimeout(150);
    expect(await readSpriteDoc(page), "cancelled stroke changed nothing").toEqual(beforeStroke);

    // Confirm: same drag released normally commits once.
    await dragCells(page, [4, 4], [7, 4]);
    await expect
      .poll(async () => pixelAt(await readSpriteDoc(page), 0, 1, 7, 4))
      .toEqual([255, 0, 0, 255]);
    for (const x of [4, 5, 6]) {
      expect(pixelAt(await readSpriteDoc(page), 0, 1, x, 4)).toEqual([255, 0, 0, 255]);
    }

    // ONE Undo reverts the whole stroke; selection survives.
    await page.locator('[data-testid="sprite-undo"]').click();
    await expect
      .poll(async () => pixelAt(await readSpriteDoc(page), 0, 1, 4, 4))
      .toEqual([0, 0, 0, 0]);
    expect(await readSpriteDoc(page), "one undo = pre-stroke document").toEqual(beforeStroke);
    await expect(page.locator('[data-testid="sprite-layer-1"]')).toHaveAttribute(
      "data-selected",
      "true",
    );
    await expect(page.locator('[data-testid="sprite-current-frame"]')).toHaveAttribute(
      "data-frame",
      "0",
    );

    // Redo replays the stroke exactly.
    await page.locator('[data-testid="sprite-redo"]').click();
    await expect
      .poll(async () => pixelAt(await readSpriteDoc(page), 0, 1, 7, 4))
      .toEqual([255, 0, 0, 255]);
    expect(pixelAt(await readSpriteDoc(page), 0, 1, 4, 4)).toEqual([255, 0, 0, 255]);
  });

  test("AC1/UI-T08/REF-ASE-01: second-frame paint + visibility toggle; first frame intact", async ({ page }) => {
    test.setTimeout(300_000);
    await bootEditor(page);
    await loadCustomScene(page);
    await openSpriteStudio(page);
    await createSprite(page, 8, 8, 12);

    // Frame 0 gets a red pixel on its base layer.
    await setColor(page, "#ff0000");
    await clickCell(page, 0, 0);
    await expect
      .poll(async () => pixelAt(await readSpriteDoc(page), 0, 0, 0, 0))
      .toEqual([255, 0, 0, 255]);
    const frame0Before = (await readSpriteDoc(page)).frames[0];

    // Frame 1 (second cuadro) with a retouch layer.
    await page.locator('[data-testid="sprite-add-frame"]').click();
    await expect
      .poll(async () => (await readSpriteDoc(page))?.frames.length)
      .toBe(2);
    await page.locator('[data-testid="sprite-frame-1"]').click();
    await page.locator('[data-testid="sprite-add-layer"]').click();
    await expect
      .poll(async () => (await readSpriteDoc(page))?.frames[1].layers.length)
      .toBe(2);
    await selectLayer(page, 1);
    await setColor(page, "#0000ff");
    await clickCell(page, 3, 3);
    await expect
      .poll(async () => flatAt(await flattenFrame(page, 1), 3, 3))
      .toEqual([0, 0, 255, 255]);

    // Drag out of the canvas and back: nothing leaks to frame 0
    // and no line is drawn across the excursion (REF-ASE-01).
    const canvasBox = await page.locator('[data-testid="sprite-canvas"]').boundingBox();
    if (!canvasBox) throw new Error("canvas has no bounding box");
    const start = await cellCenter(page, 3, 3);
    await page.mouse.move(start.x, start.y);
    await page.mouse.down();
    await page.mouse.move(canvasBox.x - 60, canvasBox.y - 40);
    const reenter = await cellCenter(page, 4, 3);
    await page.mouse.move(reenter.x, reenter.y);
    await page.mouse.up();
    await expect
      .poll(async () => pixelAt(await readSpriteDoc(page), 1, 1, 4, 3))
      .toEqual([0, 0, 255, 255]);
    expect(pixelAt(await readSpriteDoc(page), 1, 1, 2, 3)).toEqual([0, 0, 0, 0]);

    // Hide the retouch: flatten loses the blue, data stays.
    await page.locator('[data-testid="sprite-layer-vis-1"]').click();
    await expect
      .poll(async () => flatAt(await flattenFrame(page, 1), 3, 3))
      .toEqual([0, 0, 0, 0]);
    expect(pixelAt(await readSpriteDoc(page), 1, 1, 3, 3)).toEqual([0, 0, 255, 255]);
    // Show it again: flatten recovers the blue without any export step.
    await page.locator('[data-testid="sprite-layer-vis-1"]').click();
    await expect
      .poll(async () => flatAt(await flattenFrame(page, 1), 3, 3))
      .toEqual([0, 0, 255, 255]);

    // Frame 0 never changed.
    expect((await readSpriteDoc(page)).frames[0]).toEqual(frame0Before);
  });

  test("UI-T06/REF-ASE-02: fast 11px line; at 8x zoom one click paints exactly (3,4)", async ({ page }) => {
    test.setTimeout(300_000);
    await bootEditor(page);
    await loadCustomScene(page);
    await openSpriteStudio(page);
    await createSprite(page, 16, 4, 12);
    await page.locator('[data-testid="sprite-add-frame"]').click();
    await expect
      .poll(async () => (await readSpriteDoc(page))?.frames.length)
      .toBe(2);

    // One fast drag from X5 to X15 on frame 0: eleven continuous pixels.
    await setColor(page, "#ff0000");
    await dragCells(page, [5, 1], [15, 1]);
    await expect
      .poll(async () => pixelAt(await readSpriteDoc(page), 0, 0, 15, 1))
      .toEqual([255, 0, 0, 255]);
    const doc = await readSpriteDoc(page);
    for (let x = 5; x <= 15; x++) {
      expect(pixelAt(doc, 0, 0, x, 1), `line pixel ${x}`).toEqual([255, 0, 0, 255]);
    }
    expect(pixelAt(doc, 0, 0, 4, 1)).toEqual([0, 0, 0, 0]);
    expect(pixelAt(doc, 1, 0, 10, 1), "frame 2 untouched").toEqual([0, 0, 0, 0]);

    // Replace with a 4x8 canvas (guarded), zoom to 8x, paint (3,4).
    await page.locator('[data-testid="sprite-create-w"]').fill("4");
    await page.locator('[data-testid="sprite-create-h"]').fill("8");
    await page.locator('[data-testid="sprite-create"]').click();
    await expect(page.locator('[data-testid="confirm-dialog"]')).toBeVisible();
    await page.locator('[data-testid="confirm-dialog-confirm-btn"]').click();
    await expect
      .poll(async () => (await readSpriteDoc(page))?.height)
      .toBe(8);
    for (let i = 0; i < 5; i++) {
      await page.locator('[data-testid="sprite-zoom-in"]').click();
    }
    await expect(page.locator('[data-testid="sprite-zoom-level"]')).toHaveAttribute(
      "data-zoom",
      "8",
    );
    await setColor(page, "#00ffff");
    await clickCell(page, 3, 4);
    await expect
      .poll(async () => pixelAt(await readSpriteDoc(page), 0, 0, 3, 4))
      .toEqual([0, 255, 255, 255]);
    const zoomed = await readSpriteDoc(page);
    let painted = 0;
    for (const p of zoomed.frames[0].layers[0].pixels) {
      if (p[3] !== 0) painted++;
    }
    expect(painted, "exactly one pixel painted at 8x").toBe(1);
  });

  test("UI-T05/REF-ASE-13/REF-ASE-06: palette arms pencil, eyedropper, duplicate+move layers persist", async ({ page }) => {
    test.setTimeout(300_000);
    await bootEditor(page);
    await loadCustomScene(page, true);
    await openSpriteStudio(page);
    await expect(page.locator('[data-testid="sprite-palette-0"]')).toBeVisible();

    // Palette: with the eraser armed, choosing a swatch arms the
    // pencil, marks the swatch active and paints its exact color.
    await page.locator('[data-testid="sprite-tool-eraser"]').click();
    await page.locator('[data-testid="sprite-palette-0"]').click();
    await expect(page.locator('[data-testid="sprite-tool-brush"]')).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    const borderWidth = await page
      .locator('[data-testid="sprite-palette-0"]')
      .evaluate((el) => (el as HTMLElement).style.borderWidth);
    expect(borderWidth).toBe("2px");
    await clickCell(page, 1, 1);
    await expect
      .poll(async () => pixelAt(await readSpriteDoc(page), 0, 0, 1, 1))
      .toEqual([255, 0, 0, 255]);

    // Eyedropper: paint a known RGB, pick it, paint elsewhere.
    await setColor(page, "#112233");
    await clickCell(page, 2, 2);
    await expect
      .poll(async () => pixelAt(await readSpriteDoc(page), 0, 0, 2, 2))
      .toEqual([17, 34, 51, 255]);
    await page.locator('[data-testid="sprite-tool-pick"]').click();
    await clickCell(page, 2, 2);
    await expect(page.locator('[data-testid="sprite-tool-brush"]')).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    await expect(page.locator('[data-testid="sprite-color"]')).toHaveValue("#112233");
    await clickCell(page, 3, 3);
    await expect
      .poll(async () => pixelAt(await readSpriteDoc(page), 0, 0, 3, 3))
      .toEqual([17, 34, 51, 255]);

    // Duplicate the top layer, edit only the copy, move it down.
    await page.locator('[data-testid="sprite-add-layer"]').click();
    await expect
      .poll(async () => (await readSpriteDoc(page))?.frames[0].layers.length)
      .toBe(2);
    await selectLayer(page, 1);
    await setColor(page, "#0000ff");
    await clickCell(page, 0, 3);
    await expect
      .poll(async () => pixelAt(await readSpriteDoc(page), 0, 1, 0, 3))
      .toEqual([0, 0, 255, 255]);
    await page.locator('[data-testid="sprite-layer-dup-1"]').click();
    await expect
      .poll(async () => (await readSpriteDoc(page))?.frames[0].layers.length)
      .toBe(3);
    await selectLayer(page, 2);
    await setColor(page, "#ffff00");
    await clickCell(page, 1, 3);
    await expect
      .poll(async () => pixelAt(await readSpriteDoc(page), 0, 2, 1, 3))
      .toEqual([255, 255, 0, 255]);
    expect(
      pixelAt(await readSpriteDoc(page), 0, 1, 1, 3),
      "editing the copy leaves the original layer intact",
    ).toEqual([0, 0, 0, 0]);
    expect(pixelAt(await readSpriteDoc(page), 0, 2, 0, 3)).toEqual([0, 0, 255, 255]);
    await page.locator('[data-testid="sprite-layer-down-2"]').click();
    await expect
      .poll(async () =>
        (await readSpriteDoc(page)).frames[0].layers.map((l: any) => l.name).join(","),
      )
      .toBe("Layer 1,Layer 2 copy,Layer 2");

    // Reopen the studio: three layers and their pixels survive.
    await page.locator('[data-testid="sprite-close"]').click();
    await expect(page.locator('[data-testid="sprite-studio-panel"]')).toHaveCount(0);
    await openSpriteStudio(page);
    await expect
      .poll(async () => (await readSpriteDoc(page))?.frames[0].layers.length)
      .toBe(3);
    expect(pixelAt(await readSpriteDoc(page), 0, 1, 1, 3)).toEqual([255, 255, 0, 255]);
  });

  test("AC4 (web leg): hide retouch, erase it, undo restores it; base layer exact", async ({ page }) => {
    test.setTimeout(300_000);
    await bootEditor(page);
    await loadCustomScene(page);
    await openSpriteStudio(page);
    await createSprite(page, 8, 8, 12);

    await setColor(page, "#00ff00");
    await clickCell(page, 1, 1);
    await expect
      .poll(async () => pixelAt(await readSpriteDoc(page), 0, 0, 1, 1))
      .toEqual([0, 255, 0, 255]);
    await page.locator('[data-testid="sprite-add-layer"]').click();
    await expect
      .poll(async () => (await readSpriteDoc(page))?.frames[0].layers.length)
      .toBe(2);
    await selectLayer(page, 1);
    await setColor(page, "#ff0000");
    await clickCell(page, 6, 6);
    await expect
      .poll(async () => pixelAt(await readSpriteDoc(page), 0, 1, 6, 6))
      .toEqual([255, 0, 0, 255]);

    // Hide retouch: flatten loses red (base still shows), data stays.
    await page.locator('[data-testid="sprite-layer-vis-1"]').click();
    await expect
      .poll(async () => flatAt(await flattenFrame(page, 0), 6, 6))
      .toEqual([0, 0, 0, 0]);
    // Erase the hidden retouch pixel, then undo exactly that erase.
    await page.locator('[data-testid="sprite-tool-eraser"]').click();
    await clickCell(page, 6, 6);
    await expect
      .poll(async () => pixelAt(await readSpriteDoc(page), 0, 1, 6, 6))
      .toEqual([0, 0, 0, 0]);
    await page.locator('[data-testid="sprite-undo"]').click();
    await expect
      .poll(async () => pixelAt(await readSpriteDoc(page), 0, 1, 6, 6))
      .toEqual([255, 0, 0, 255]);
    // The original source (base layer) was never altered.
    expect(pixelAt(await readSpriteDoc(page), 0, 0, 1, 1)).toEqual([0, 255, 0, 255]);
    const base = (await readSpriteDoc(page)).frames[0].layers[0].pixels;
    expect(base.filter((p: number[]) => p[3] !== 0)).toHaveLength(1);
  });
});
