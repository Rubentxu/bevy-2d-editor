/**
 * TASK-772 — Trazar y corregir una colisión sobre la silueta del sprite.
 *
 * Drives the real editor over the Rust/WASM engine (own vite port via
 * playwright.task772.config.ts):
 * - AC1: from an asymmetric sprite (12×12 L: full-height left bar plus
 *   a bottom foot, anchor BottomLeft, non-uniform scale 2×1), open
 *   Colisiones full-window from Scene, trace its alpha, and see the
 *   contour, simplification and convex pieces overlaid on the sprite.
 *   Dragging one vertex commits through Rust as ONE operation.
 * - AC3 (GUI lane): one Deshacer reverts the whole drag (hash and
 *   vertex back); an invalid drag (vertex 2 onto vertex 0) is refused
 *   naming the vertex and keeps the last valid result; closing and
 *   reopening the studio reproduces pivot/scale placement, pieces
 *   and vertex positions exactly.
 * AC2 (SetPhysicsStudioState vs the `physics-*` CLI lane on the same
 * revision) is proven headlessly in
 * `crates/editor-application/tests/physics_cli.rs`; rigid-body
 * simulation is out of scope by AC3 and is never claimed here.
 */
import { expect, test, type Page } from "@playwright/test";
import { PNG } from "pngjs";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { openMenu } from "./helpers/canonical-ui";

const WASM_LOAD_TIMEOUT = 120_000;
/** Asset id (equals its file name; stored under OPFS `resources/`). */
const ASSET_ID = "task772-l.png";

/** Asymmetric L: cols 0..4 full height + foot rows 8..12 (y-down PNG). */
function asymmetricPngBase64(): string {
  const png = new PNG({ width: 12, height: 12 });
  for (let y = 0; y < 12; y++) {
    for (let x = 0; x < 12; x++) {
      const idx = (y * 12 + x) << 2;
      const opaque = x < 4 || y >= 8;
      png.data[idx] = 30;
      png.data[idx + 1] = 140;
      png.data[idx + 2] = 220;
      png.data[idx + 3] = opaque ? 255 : 0;
    }
  }
  return PNG.sync.write(png).toString("base64");
}

const CUSTOM_SCENE = {
  version: "0.1",
  scene_id: "task772-physics-scene",
  name: "Task772 Physics Scene",
  entities: [
    {
      id: "hero",
      name: "Hero",
      components: [
        { type_id: "editor.Name", values: { name: "Hero" } },
        {
          type_id: "editor.Transform2D",
          values: {
            translation: { x: 0, y: 0 },
            rotation: 0,
            scale: { x: 2, y: 1 },
          },
        },
        {
          type_id: "editor.Sprite2D",
          values: {
            asset: ASSET_ID,
            color: { r: 1, g: 1, b: 1, a: 1 },
            anchor: "BottomLeft",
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
    () =>
      typeof (window as any).__editorTest__?.load_scene_json === "function" &&
      typeof (window as any).__editorTest__?.import_asset_file === "function",
    undefined,
    { timeout: WASM_LOAD_TIMEOUT },
  );
}

async function seedScene(page: Page): Promise<void> {
  // Seed through the canonical asset import (WASM store + OPFS mirror
  // stay consistent; a raw opfs_save_binary bypasses the mirror the
  // read path consults).
  await page.evaluate(async (b64: string) => {
    const binary = atob(b64);
    const bytes = new Uint8Array(binary.length);
    for (let i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i);
    const raw = await (window as any).__editorTest__.import_asset_file(
      "task772-l.png",
      "image/png",
      bytes,
    );
    const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
    if (!parsed?.ok) {
      throw new Error("seed png failed: " + JSON.stringify(parsed));
    }
  }, asymmetricPngBase64());
  await page.evaluate((scene) => {
    (window as any).__editorTest__.load_scene_json(JSON.stringify(scene));
  }, CUSTOM_SCENE);
  await expect(
    page.locator('[data-testid="hierarchy-entity-hero"]'),
  ).toBeVisible({ timeout: 30_000 });
}

async function openPhysicsStudio(page: Page): Promise<void> {
  if (await page.locator('[data-testid="studio-window"]').isVisible()) {
    await page.locator('[data-testid="studio-back"]').click();
    await expect(page.locator('[data-testid="editor-shell"]')).toBeVisible({
      timeout: 30_000,
    });
  }
  const toolsMenu = await openMenu(page, "tools");
  await toolsMenu.locator('[data-testid="menu-item-physics-studio"]').click();
  await expect(page.locator('[data-testid="studio-window"]')).toBeVisible({
    timeout: 30_000,
  });
  await expect(page.locator('[data-testid="studio-window"]')).toHaveAttribute(
    "data-studio",
    "physics",
  );
  await expect(
    page.locator('[data-testid="physics-studio-panel"]'),
  ).toBeVisible();
}

async function dragVertex(
  page: Page,
  testId: string,
  dx: number,
  dy: number,
): Promise<void> {
  const vertex = page.locator(`[data-testid="${testId}"]`);
  const box = await vertex.boundingBox();
  if (!box) throw new Error(`vertex ${testId} has no bounding box`);
  const cx = box.x + box.width / 2;
  const cy = box.y + box.height / 2;
  await page.mouse.move(cx, cy);
  await page.mouse.down();
  await page.mouse.move(cx + dx, cy + dy, { steps: 8 });
  await page.mouse.up();
}

async function dragVertexBeyond(
  page: Page,
  fromTestId: string,
  toTestId: string,
  overshootX: number,
  overshootY: number,
): Promise<void> {
  const from = await page
    .locator(`[data-testid="${fromTestId}"]`)
    .boundingBox();
  const to = await page.locator(`[data-testid="${toTestId}"]`).boundingBox();
  if (!from || !to) throw new Error("vertex bounding box missing");
  const fx = from.x + from.width / 2;
  const fy = from.y + from.height / 2;
  const tx = to.x + to.width / 2 + overshootX;
  const ty = to.y + to.height / 2 + overshootY;
  await page.mouse.move(fx, fy);
  await page.mouse.down();
  await page.mouse.move(tx, ty, { steps: 10 });
  await page.mouse.up();
}

function hashText(page: Page) {
  return page.locator('[data-testid="physics-hash"]');
}

test("TASK-772 Colisiones: trace the silhouette, drag one vertex as one operation, undo, invalid drag preserved, reopen parity", async ({
  page,
}) => {
  test.setTimeout(240_000);
  await bootEditor(page);
  await seedScene(page);
  await openPhysicsStudio(page);

  // Sprite entity preselected; its texture renders on the stage with
  // the stored anchor/scale placement.
  await expect(
    page.locator('[data-testid="physics-entity-select"]'),
  ).toHaveValue("hero");
  await expect(
    page.locator('[data-testid="physics-sprite-image"]'),
  ).toBeVisible({
    timeout: 30_000,
  });

  // AC1: trace from the sprite alpha; contour, simplification and
  // convex pieces overlay the sprite.
  await page.locator('[data-testid="physics-trace"]').click();
  await expect(page.locator('[data-testid="physics-contour-0"]')).toBeVisible({
    timeout: 30_000,
  });
  await expect(
    page.locator('[data-testid="physics-simplified-0"]'),
  ).toBeVisible();
  await expect(page.locator('[data-testid="physics-piece-0"]')).toBeVisible();
  await expect(hashText(page)).toBeVisible();
  const hashAfterTrace = (await hashText(page).textContent()) ?? "";
  expect(hashAfterTrace).toContain("bake_hash");
  // Placement summary reflects the stored anchor/scale (AC3 inputs).
  await expect(page.locator('[data-testid="physics-placement"]')).toContainText(
    "BottomLeft",
  );
  await expect(page.locator('[data-testid="physics-placement"]')).toContainText(
    "2×1",
  );
  const vertex00 = page.locator('[data-testid="physics-vertex-0-0"]');
  await expect(vertex00).toHaveAttribute("data-model-x", "0");
  await expect(vertex00).toHaveAttribute("data-model-y", "0");

  // Layer toggles hide/show their layer (presentation only).
  await page.locator('[data-testid="physics-layer-pieces"]').click();
  await expect(page.locator('[data-testid="physics-piece-0"]')).toHaveCount(0);
  await page.locator('[data-testid="physics-layer-pieces"]').click();
  await expect(page.locator('[data-testid="physics-piece-0"]')).toBeVisible();

  // AC1: drag vertex 0 — Rust rebakes; status confirms one operation
  // and the hash changes exactly once with the committed vertex.
  await dragVertex(page, "physics-vertex-0-0", 36, 12);
  await expect(page.locator('[data-testid="physics-status"]')).toContainText(
    "one operation",
    { timeout: 30_000 },
  );
  await expect
    .poll(async () => (await hashText(page).textContent()) ?? "")
    .not.toBe(hashAfterTrace);
  const hashAfterDrag = (await hashText(page).textContent()) ?? "";
  const movedX = Number(await vertex00.getAttribute("data-model-x"));
  expect(movedX).toBeGreaterThan(0);

  // AC1/AC3: ONE undo reverts the whole drag (hash + vertex back).
  await page.locator('[data-testid="physics-undo"]').click();
  await expect
    .poll(async () => (await hashText(page).textContent()) ?? "")
    .toBe(hashAfterTrace);
  await expect(vertex00).toHaveAttribute("data-model-x", "0");
  await expect(vertex00).toHaveAttribute("data-model-y", "0");
  expect(hashAfterDrag).not.toBe(hashAfterTrace);

  // AC3: an invalid drag (vertex 0 dragged beyond vertex 2, so the
  // closing edge crosses the bar) is refused naming the vertex; the
  // last valid result (hash, vertex) is preserved.
  await dragVertexBeyond(
    page,
    "physics-vertex-0-0",
    "physics-vertex-0-2",
    30,
    -10,
  );
  await expect(page.locator('[data-testid="physics-error"]')).toBeVisible({
    timeout: 30_000,
  });
  await expect(page.locator('[data-testid="physics-error"]')).toContainText(
    "vertex 0",
  );
  await expect
    .poll(async () => (await hashText(page).textContent()) ?? "")
    .toBe(hashAfterTrace);
  await expect(vertex00).toHaveAttribute("data-model-x", "0");
  await expect(vertex00).toHaveAttribute("data-model-y", "0");

  // AC3: reopening reproduces placement (anchor/scale text), hash,
  // pieces and vertex screen positions exactly.
  const placementBefore =
    (await page.locator('[data-testid="physics-placement"]').textContent()) ??
    "";
  const boxBefore = await page
    .locator('[data-testid="physics-vertex-0-1"]')
    .boundingBox();
  const piecesBefore = await page
    .locator('[data-testid^="physics-piece-"]')
    .count();
  expect(piecesBefore).toBeGreaterThan(0);

  await page.locator('[data-testid="studio-back"]').click();
  await expect(page.locator('[data-testid="editor-shell"]')).toBeVisible({
    timeout: 30_000,
  });
  await openPhysicsStudio(page);

  await expect(hashText(page)).toBeVisible();
  await expect
    .poll(async () => (await hashText(page).textContent()) ?? "")
    .toBe(hashAfterTrace);
  const placementAfter =
    (await page.locator('[data-testid="physics-placement"]').textContent()) ??
    "";
  expect(placementAfter).toBe(placementBefore);
  await expect(page.locator('[data-testid="physics-piece-0"]')).toBeVisible({
    timeout: 30_000,
  });
  expect(await page.locator('[data-testid^="physics-piece-"]').count()).toBe(
    piecesBefore,
  );
  const boxAfter = await page
    .locator('[data-testid^="physics-vertex-"]')
    .first()
    .boundingBox();
  const box01After = await page
    .locator('[data-testid="physics-vertex-0-1"]')
    .boundingBox();
  expect(boxBefore).not.toBeNull();
  expect(box01After).not.toBeNull();
  expect(Math.abs((box01After?.x ?? 0) - (boxBefore?.x ?? 0))).toBeLessThan(2);
  expect(Math.abs((box01After?.y ?? 0) - (boxBefore?.y ?? 0))).toBeLessThan(2);
  expect(boxAfter).not.toBeNull();
});
