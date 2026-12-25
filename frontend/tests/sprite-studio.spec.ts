/**
 * sprite-studio — TASK-222 (C16) real-GUI evidence for the Sprite
 * Studio.
 *
 * Drives the actual panel on the real editor (WASM engine via the
 * dev server): create a sprite, paint a pixel through the canvas,
 * assert the Rust document (read back through the same
 * `get_sprite_studio` bridge the panel uses, never React state)
 * carries the exact RGBA value, undo/redo the paint through the
 * document command log, add a second frame and paint it blue,
 * verify a symmetry-painted pixel pair from the model symmetry,
 * export (download) the sidecar, and assert the scene snapshot
 * carries the persisted `sprite_studio` document. Pixel logic is
 * asserted in the document, not merely in the view.
 *
 * @full — needs the WASM engine via the dev server.
 * Run: `bld e2e npx playwright test --config=playwright.full.config.ts tests/sprite-studio.spec.ts --workers=1`
 */

import { expect, test, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { openMenu } from "./helpers/canonical-ui";

const WASM_LOAD_TIMEOUT = 120_000;

const CUSTOM_SCENE = {
  version: "0.1",
  scene_id: "sprite-scene",
  name: "Sprite Scene",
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

/** Read the persisted sprite document through the production bridge. */
async function readSpriteDoc(page: Page): Promise<any> {
  return page.evaluate(() => {
    const w = window as any;
    const raw = (w as any).__editorTest__.get_sprite_studio();
    const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
    return parsed?.state?.document ?? null;
  });
}

function pixelAt(doc: any, frame: number, layer: number, x: number, y: number): any {
  return doc.frames[frame].layers[layer].pixels[y * doc.width + x];
}

async function setColor(page: Page, hex: string) {
  await page.locator('[data-testid="sprite-color"]').evaluate(
    (el, value) => {
      const input = el as HTMLInputElement;
      // Bypass React's controlled-value tracker so onChange fires.
      const setter = Object.getOwnPropertyDescriptor(
        window.HTMLInputElement.prototype,
        "value",
      )?.set;
      setter?.call(input, value);
      input.dispatchEvent(new Event("input", { bubbles: true }));
      input.dispatchEvent(new Event("change", { bubbles: true }));
    },
    hex,
  );
}

test.describe(
  "Sprite Studio (TASK-222)",
  { tag: ["@full"] },
  () => {
    test("create, paint, undo/redo, add frame, symmetry, export; snapshot carries document", async ({
      page,
    }) => {
      test.setTimeout(300_000);
      const pageErrors: string[] = [];
      page.on("pageerror", (error) => pageErrors.push(String(error)));

      await page.goto("/?skip-welcome=1");
      await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
        timeout: WASM_LOAD_TIMEOUT,
      });
      await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
      await page.evaluate(() => {
        document.querySelector('[data-testid="welcome-overlay"]')?.remove();
      });

      await page.waitForFunction(
        () => typeof (window as any).__editorTest__.load_scene_json === "function",
        undefined,
        { timeout: WASM_LOAD_TIMEOUT },
      );
      await page.evaluate((scene) => {
        (window as any).__editorTest__.load_scene_json(JSON.stringify(scene));
      }, CUSTOM_SCENE);

      // Open the Studio through the real Tools/View menu entry.
      const toolsMenu = await openMenu(page, "tools");
      await toolsMenu.locator('[data-testid="menu-item-sprite-studio"]').click();
      const panel = page.locator('[data-testid="sprite-studio-panel"]');
      await expect(panel).toBeVisible({ timeout: 30_000 });

      // 1) Create a 4x4 sprite at 12 fps through the panel.
      await page.locator('[data-testid="sprite-create-w"]').fill("4");
      await page.locator('[data-testid="sprite-create-h"]').fill("4");
      await page.locator('[data-testid="sprite-create-fps"]').fill("12");
      await page.locator('[data-testid="sprite-create"]').click();
      await expect
        .poll(async () => (await readSpriteDoc(page))?.width ?? null, { timeout: 30_000 })
        .toBe(4);
      await expect(page.locator('[data-testid="sprite-cell-0-0"]')).toBeVisible();

      // 2) Paint cell (1,1) red; the Rust document must carry it.
      await setColor(page, "#ff0000");
      await page.locator('[data-testid="sprite-cell-1-1"]').click();
      await expect
        .poll(async () => pixelAt(await readSpriteDoc(page), 0, 0, 1, 1), {
          timeout: 30_000,
        })
        .toEqual([255, 0, 0, 255]);

      // 3) Undo clears the pixel; redo restores it (document log).
      await page.locator('[data-testid="sprite-undo"]').click();
      await expect
        .poll(async () => pixelAt(await readSpriteDoc(page), 0, 0, 1, 1), {
          timeout: 30_000,
        })
        .toEqual([0, 0, 0, 0]);
      await page.locator('[data-testid="sprite-redo"]').click();
      await expect
        .poll(async () => pixelAt(await readSpriteDoc(page), 0, 0, 1, 1), {
          timeout: 30_000,
        })
        .toEqual([255, 0, 0, 255]);

      // 4) Symmetry: paint (0,2) with Mirror H → mirror pixel (3,2) too.
      await page.locator('[data-testid="sprite-sym-h"]').check();
      await setColor(page, "#00ff00");
      await page.locator('[data-testid="sprite-cell-0-2"]').click();
      await expect
        .poll(async () => pixelAt(await readSpriteDoc(page), 0, 0, 3, 2), {
          timeout: 30_000,
        })
        .toEqual([0, 255, 0, 255]);
      expect(pixelAt(await readSpriteDoc(page), 0, 0, 0, 2)).toEqual([0, 255, 0, 255]);
      await page.locator('[data-testid="sprite-sym-h"]').uncheck();

      // 5) Add a frame, select it, paint it blue; frame 0 unchanged.
      await page.locator('[data-testid="sprite-add-frame"]').click();
      await expect
        .poll(async () => (await readSpriteDoc(page))?.frames?.length ?? 0, {
          timeout: 30_000,
        })
        .toBe(2);
      await page.locator('[data-testid="sprite-frame-1"]').click();
      await setColor(page, "#0000ff");
      await page.locator('[data-testid="sprite-cell-2-0"]').click();
      await expect
        .poll(async () => pixelAt(await readSpriteDoc(page), 1, 0, 2, 0), {
          timeout: 30_000,
        })
        .toEqual([0, 0, 255, 255]);
      const docNow = await readSpriteDoc(page);
      expect(pixelAt(docNow, 0, 0, 1, 1)).toEqual([255, 0, 0, 255]);

      // 6) Export downloads the sidecar document.
      const downloadPromise = page.waitForEvent("download", { timeout: 30_000 });
      await page.locator('[data-testid="sprite-export"]').click();
      const download = await downloadPromise;
      expect(download.suggestedFilename()).toBe("sprite.sprite.json");

      // 7) The scene snapshot carries the persisted sprite document.
      const snapshot: any = await page.evaluate(() => {
        const raw = (window as any).__editorTest__.get_scene_snapshot();
        return typeof raw === "string" ? JSON.parse(raw) : raw;
      });
      expect(snapshot.sprite_studio, "sprite_studio persisted in scene snapshot").toBeTruthy();
      expect(snapshot.sprite_studio.document.width).toBe(4);
      expect(snapshot.sprite_studio.document.frames.length).toBe(2);
      expect(
        pixelAt(snapshot.sprite_studio.document, 1, 0, 2, 0),
      ).toEqual([0, 0, 255, 255]);

      expect(pageErrors, "no page errors during the sprite studio flow").toEqual([]);
    });
  },
);
