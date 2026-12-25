/**
 * atlas-texture-set — TASK-221 (C15) real-GUI evidence for
 * texture-set mode in the Atlas Studio.
 *
 * Drives the actual panel on the real editor (WASM engine via the
 * dev server): add frames, declare a texture set over
 * color/normal/emissive with 1x + 0.5x variants, repack in Rust,
 * and assert through the production `atlas_studio_*` bridge that
 * the persisted document carries the set config plus ONE shared
 * plan covering every expanded variant frame without overlaps;
 * undo/redo of the repack restores the prior state; the scene
 * snapshot carries `atlas_studio.texture_set`. Bitmap occupancy
 * packing is CLI-only (needs pixel masks) and is not exercised
 * here — see the Rust CLI focal suite.
 *
 * @full — needs the WASM engine via the dev server.
 * Run: `bld e2e npx playwright test --config=playwright.full.config.ts tests/atlas-texture-set.spec.ts --workers=1`
 */

import { expect, test, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { openMenu } from "./helpers/canonical-ui";

const WASM_LOAD_TIMEOUT = 120_000;

const CUSTOM_SCENE = {
  version: "0.1",
  scene_id: "atlas-set-scene",
  name: "Atlas Set Scene",
  entities: [
    {
      id: "atlas-set-target",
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

/** Read the persisted atlas state through the production bridge. */
async function readAtlasState(page: Page): Promise<any> {
  return page.evaluate(() => {
    const w = window as any;
    const raw = (w as any).__editorTest__.get_atlas_studio();
    const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
    return parsed?.state ?? null;
  });
}

function assertNoOverlap(plan: any) {
  const canonical = (plan.frames ?? []).filter(
    (f: any) => f.canonical_id === f.id,
  );
  for (let i = 0; i < canonical.length; i++) {
    for (let j = i + 1; j < canonical.length; j++) {
      const a = canonical[i];
      const b = canonical[j];
      if (a.atlas_index !== b.atlas_index) continue;
      const ra = a.atlas_rect;
      const rb = b.atlas_rect;
      const overlaps =
        ra.x < rb.x + rb.w &&
        rb.x < ra.x + ra.w &&
        ra.y < rb.y + rb.h &&
        rb.y < ra.y + ra.h;
      expect(overlaps, `frames ${a.id} and ${b.id} must not overlap`).toBe(
        false,
      );
    }
  }
}

test.describe(
  "Atlas Texture Set (TASK-221)",
  { tag: ["@full"] },
  () => {
    test("set mode expands variants into one shared plan; undo/redo restores it", async ({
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

      const toolsMenu = await openMenu(page, "tools");
      await toolsMenu.locator('[data-testid="menu-item-atlas-studio"]').click();
      const panel = page.locator('[data-testid="atlas-studio-panel"]');
      await expect(panel).toBeVisible({ timeout: 30_000 });

      // 1) Add two logical frames through the panel controls.
      await page.locator('[data-testid="atlas-add-id"]').fill("hero");
      await page.locator('[data-testid="atlas-add-w"]').fill("32");
      await page.locator('[data-testid="atlas-add-h"]').fill("24");
      await page.locator('[data-testid="atlas-add-button"]').click();
      await expect(
        page.locator('[data-testid="atlas-source-hero"]'),
      ).toBeVisible({ timeout: 30_000 });
      await page.locator('[data-testid="atlas-add-id"]').fill("tile");
      await page.locator('[data-testid="atlas-add-w"]').fill("16");
      await page.locator('[data-testid="atlas-add-h"]').fill("16");
      await page.locator('[data-testid="atlas-add-button"]').click();
      await expect(
        page.locator('[data-testid="atlas-source-tile"]'),
      ).toBeVisible({ timeout: 30_000 });

      // 2) Declare the texture set: color+normal+emissive (defaults
      //    checked) with 1x and 0.5x variants, then repack.
      await page.locator('[data-testid="atlas-variants"]').fill("1x:1, 0.5x:0.5");
      await page.locator('[data-testid="atlas-apply-set"]').click();
      await expect(
        page.locator('[data-testid="atlas-set-summary"]'),
      ).toContainText("color", { timeout: 30_000 });
      await page.locator('[data-testid="atlas-repack"]').click();
      await expect
        .poll(
          async () => (await readAtlasState(page))?.plan?.frames?.length ?? 0,
          { timeout: 30_000 },
        )
        .toBe(4);

      const packed = await readAtlasState(page);
      expect(packed.texture_set, "set config persisted").toBeTruthy();
      expect(packed.texture_set.maps).toEqual(["color", "normal", "emissive"]);
      const ids = packed.plan.frames.map((f: any) => f.id).sort();
      expect(ids).toEqual(["hero", "hero@0.5x", "tile", "tile@0.5x"]);
      assertNoOverlap(packed.plan);
      const fingerprint = packed.plan.fingerprint;
      expect(fingerprint).toBeTruthy();
      await expect(
        page.locator('[data-testid="atlas-frame-hero@0.5x"]'),
      ).toBeVisible();

      // 3) Undo the repack (plan clears, set config remains), redo
      //    restores the exact fingerprint.
      const undoBtn = page.locator('[data-testid="atlas-undo"]');
      await undoBtn.click();
      await expect
        .poll(
          async () => (await readAtlasState(page))?.plan?.fingerprint ?? null,
          { timeout: 30_000 },
        )
        .toBeNull();
      const afterUndo = await readAtlasState(page);
      expect(afterUndo.texture_set, "set config survives repack undo").toBeTruthy();
      await page.locator('[data-testid="atlas-redo"]').click();
      await expect
        .poll(
          async () => (await readAtlasState(page))?.plan?.fingerprint ?? null,
          { timeout: 30_000 },
        )
        .toBe(fingerprint);

      // 4) The scene snapshot carries the persisted set + plan.
      const snapshot: any = await page.evaluate(() => {
        const raw = (window as any).__editorTest__.get_scene_snapshot();
        return typeof raw === "string" ? JSON.parse(raw) : raw;
      });
      expect(snapshot.atlas_studio?.texture_set).toBeTruthy();
      expect(snapshot.atlas_studio.plan.fingerprint).toBe(fingerprint);
      expect(snapshot.atlas_studio.plan.frames.length).toBe(4);

      expect(pageErrors, "no page errors during the texture-set flow").toEqual(
        [],
      );
    });
  },
);
