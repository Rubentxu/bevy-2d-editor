/**
 * atlas-studio — TASK-220 (C14) real-GUI evidence for the Atlas
 * Studio.
 *
 * Drives the actual panel on the real editor (WASM engine via the
 * dev server): add frames, apply options, repack, assert the Rust
 * document (read back through the same `atlas_studio_*` bridge the
 * panel uses, never React state) carries a valid non-overlapping
 * plan, then undo/redo the repack through the document command log
 * and assert the previous plan's fingerprint is restored. The
 * scene snapshot (the document shape the SDK reopens) must carry
 * the persisted `atlas_studio` plan.
 *
 * @full — needs the WASM engine via the dev server.
 * Run: `bld e2e npx playwright test --config=playwright.full.config.ts tests/atlas-studio.spec.ts --workers=1`
 */

import { expect, test, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { openMenu } from "./helpers/canonical-ui";

const WASM_LOAD_TIMEOUT = 120_000;

const CUSTOM_SCENE = {
  version: "0.1",
  scene_id: "atlas-scene",
  name: "Atlas Scene",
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
  "Atlas Studio (TASK-220)",
  { tag: ["@full"] },
  () => {
    test("add frames, repack, undo/redo restores previous plan, snapshot carries it", async ({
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
      await toolsMenu.locator('[data-testid="menu-item-atlas-studio"]').click();
      const panel = page.locator('[data-testid="atlas-studio-panel"]');
      await expect(panel).toBeVisible({ timeout: 30_000 });

      // 1) Add two frames through the panel controls.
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

      // 2) Apply options (padding 2) and repack in Rust.
      await page.locator('[data-testid="atlas-padding"]').fill("2");
      await page.locator('[data-testid="atlas-apply-options"]').click();
      await page.locator('[data-testid="atlas-repack"]').click();
      await expect(
        page.locator('[data-testid="atlas-plan-summary"]'),
      ).toContainText("Sheets: 1", { timeout: 30_000 });
      await expect(
        page.locator('[data-testid="atlas-frame-hero"]'),
      ).toBeVisible();

      const stateAfterPack = await readAtlasState(page);
      expect(stateAfterPack, "atlas state persisted in document").toBeTruthy();
      expect(stateAfterPack.plan.frames.length).toBe(2);
      expect(stateAfterPack.plan.fingerprint).toBeTruthy();
      assertNoOverlap(stateAfterPack.plan);
      const fingerprintP1 = stateAfterPack.plan.fingerprint;

      // 3) Add a third frame (clears the plan) and repack again.
      await page.locator('[data-testid="atlas-add-id"]').fill("extra");
      await page.locator('[data-testid="atlas-add-w"]').fill("8");
      await page.locator('[data-testid="atlas-add-h"]').fill("8");
      await page.locator('[data-testid="atlas-add-button"]').click();
      await expect(
        page.locator('[data-testid="atlas-source-extra"]'),
      ).toBeVisible({ timeout: 30_000 });
      await page.locator('[data-testid="atlas-repack"]').click();
      await expect
        .poll(
          async () => (await readAtlasState(page))?.plan?.frames?.length ?? 0,
          { timeout: 30_000 },
        )
        .toBe(3);
      const fingerprintP2 = (await readAtlasState(page)).plan.fingerprint;
      expect(fingerprintP2).not.toBe(fingerprintP1);
      assertNoOverlap((await readAtlasState(page)).plan);

      // 4) Undo twice (repack, then the add) restores plan P1;
      //    redo twice brings plan P2 back.
      const undoBtn = page.locator('[data-testid="atlas-undo"]');
      await undoBtn.click();
      await undoBtn.click();
      await expect
        .poll(
          async () => (await readAtlasState(page))?.plan?.fingerprint ?? null,
          { timeout: 30_000 },
        )
        .toBe(fingerprintP1);
      const redoBtn = page.locator('[data-testid="atlas-redo"]');
      await redoBtn.click();
      await redoBtn.click();
      await expect
        .poll(
          async () => (await readAtlasState(page))?.plan?.fingerprint ?? null,
          { timeout: 30_000 },
        )
        .toBe(fingerprintP2);

      // 5) The scene snapshot carries the persisted atlas plan.
      const snapshot: any = await page.evaluate(() => {
        const raw = (window as any).__editorTest__.get_scene_snapshot();
        return typeof raw === "string" ? JSON.parse(raw) : raw;
      });
      expect(
        snapshot.atlas_studio,
        "atlas_studio persisted in scene snapshot",
      ).toBeTruthy();
      expect(snapshot.atlas_studio.plan.fingerprint).toBe(fingerprintP2);
      expect(snapshot.atlas_studio.plan.frames.length).toBe(3);

      expect(pageErrors, "no page errors during the atlas studio flow").toEqual(
        [],
      );
    });
  },
);
