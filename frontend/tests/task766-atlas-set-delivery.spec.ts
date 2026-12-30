/**
 * TASK-766 — Entregar un conjunto coherente de color, normales y emisión.
 *
 * Drives the real Atlas Studio panel over the WASM engine (own vite
 * port via playwright.task766.config.ts):
 * - AC1: choose maps (color/normal/emissive) and variants (1x + 0.5x);
 *   BEFORE applying/writing, the delivery review flags absences
 *   (no map chosen, malformed variant, unapplied draft changes,
 *   frames without declared map pixels). After repack, the review
 *   signals the EFFECTIVE destination of every sheet under the
 *   applied set (`<mapa>/atlas_<n>.png` per sheet + `plan.json`).
 * - AC3 (web): without a host nothing is announced as generated —
 *   the no-host note states web generates no files and the write is
 *   delegated to `editor-scene-cli atlas-pack-set`. The native
 *   dimension diagnostic + previous-delivery preservation is
 *   covered by the Rust focal suite.
 */

import { expect, test, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { openMenu } from "./helpers/canonical-ui";

const WASM_LOAD_TIMEOUT = 120_000;

const CUSTOM_SCENE = {
  version: "0.1",
  scene_id: "task766-atlas-set-scene",
  name: "Task766 Atlas Set Scene",
  entities: [
    {
      id: "task766-target",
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

async function readAtlasState(page: Page): Promise<any> {
  return page.evaluate(() => {
    const w = window as any;
    const raw = w.__editorTest__.get_atlas_studio();
    const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
    return parsed?.state ?? null;
  });
}

async function addFrame(
  page: Page,
  panel: ReturnType<Page["locator"]>,
  id: string,
  w: string,
  h: string,
) {
  await page.locator('[data-testid="atlas-add-id"]').fill(id);
  await page.locator('[data-testid="atlas-add-w"]').fill(w);
  await page.locator('[data-testid="atlas-add-h"]').fill(h);
  await page.locator('[data-testid="atlas-add-button"]').click();
  await expect(page.locator(`[data-testid="atlas-source-${id}"]`)).toBeVisible({
    timeout: 30_000,
  });
  void panel;
}

test.describe(
  "Atlas coherent texture-set delivery (TASK-766)",
  { tag: ["@full"] },
  () => {
    test("review before writing, effective destination per sheet, no false generated claim", async ({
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
        () =>
          typeof (window as any).__editorTest__.load_scene_json === "function",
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

      await addFrame(page, panel, "hero", "32", "24");
      await addFrame(page, panel, "tile", "16", "16");

      const review = page.locator('[data-testid="atlas-set-delivery-review"]');
      await expect(review).toBeVisible({ timeout: 30_000 });

      // AC1 pre-write review: uncheck every map and break the variant
      // format; both absences must be flagged BEFORE applying.
      await page.locator('[data-testid="atlas-map-color"]').uncheck();
      await page.locator('[data-testid="atlas-map-normal"]').uncheck();
      await page.locator('[data-testid="atlas-map-emissive"]').uncheck();
      await page.locator('[data-testid="atlas-variants"]').fill("1x");
      await expect(
        page.locator('[data-testid="atlas-set-review-no-maps"]'),
      ).toBeVisible({ timeout: 30_000 });
      await expect(
        page.locator('[data-testid="atlas-set-review-malformed-variants"]'),
      ).toContainText("1x", { timeout: 30_000 });
      // Manual frames declare no map pixels: the review says so.
      await expect(
        page.locator('[data-testid="atlas-set-review-missing-pixels"]'),
      ).toContainText("hero", { timeout: 30_000 });

      // Choose maps + variants and apply through the Rust bridge.
      await page.locator('[data-testid="atlas-map-color"]').check();
      await page.locator('[data-testid="atlas-map-normal"]').check();
      await page.locator('[data-testid="atlas-map-emissive"]').check();
      await page
        .locator('[data-testid="atlas-variants"]')
        .fill("1x:1, 0.5x:0.5");
      await page.locator('[data-testid="atlas-apply-set"]').click();
      await expect(
        page.locator('[data-testid="atlas-set-summary"]'),
      ).toContainText("color", { timeout: 30_000 });
      await expect(
        page.locator('[data-testid="atlas-set-review-no-maps"]'),
      ).toBeHidden({ timeout: 30_000 });
      await expect(
        page.locator('[data-testid="atlas-set-review-malformed-variants"]'),
      ).toBeHidden({ timeout: 30_000 });

      // Applied but not repacked: destinations pending.
      await expect(
        page.locator('[data-testid="atlas-set-destinations-pending"]'),
      ).toBeVisible({ timeout: 30_000 });

      await page.locator('[data-testid="atlas-repack"]').click();
      await expect
        .poll(
          async () => (await readAtlasState(page))?.plan?.frames?.length ?? 0,
          {
            timeout: 30_000,
          },
        )
        .toBe(4);

      const state = await readAtlasState(page);
      expect(state.texture_set.maps).toEqual(["color", "normal", "emissive"]);
      expect(state.texture_set.variants).toEqual([
        { name: "1x", scale: 1 },
        { name: "0.5x", scale: 0.5 },
      ]);
      const sheetIndexes: number[] = [
        ...new Set(state.plan.sheets.map((s: any) => s.index as number)),
      ].sort();
      expect(sheetIndexes.length).toBeGreaterThan(0);

      // AC1: effective destination of every sheet, per applied map.
      const destinations = page.locator(
        '[data-testid="atlas-set-destinations"]',
      );
      await expect(destinations).toBeVisible({ timeout: 30_000 });
      for (const index of sheetIndexes) {
        for (const slug of ["color", "normal", "emissive"]) {
          await expect(
            page.locator(
              `[data-testid="atlas-set-sheet-destination-${index}-${slug}"]`,
            ),
          ).toContainText(`${slug}/atlas_${index}.png`, { timeout: 30_000 });
        }
      }
      await expect(
        page.locator('[data-testid="atlas-set-plan-destination"]'),
      ).toContainText("plan.json", { timeout: 30_000 });

      // AC3 web: no host, no file announced as generated. The review
      // states web generates nothing and delegates to atlas-pack-set.
      const reviewText = (await review.innerText()).toLowerCase();
      expect(reviewText, "no-host honesty").toContain(
        "no se genera ningún archivo",
      );
      expect(reviewText, "delegated write named").toContain("atlas-pack-set");
      expect(reviewText, "no false success claim").not.toContain(
        "archivos generados",
      );
      expect(reviewText, "no false success claim").not.toContain(
        "generated files",
      );

      // Undo clears the plan: destinations fall back to pending.
      await page.locator('[data-testid="atlas-undo"]').click();
      await expect
        .poll(
          async () => (await readAtlasState(page))?.plan?.fingerprint ?? null,
          {
            timeout: 30_000,
          },
        )
        .toBeNull();
      await expect(
        page.locator('[data-testid="atlas-set-destinations-pending"]'),
      ).toBeVisible({ timeout: 30_000 });

      expect(pageErrors, "no page errors during the delivery flow").toEqual([]);
    });
  },
);
