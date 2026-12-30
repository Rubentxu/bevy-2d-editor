/**
 * TASK-774 — Editar relieve y normales en una vista iluminada del sprite.
 *
 * Drives the real editor over the Rust/WASM engine (own vite port
 * via playwright.task774.config.ts):
 * - AC1: in the full-window Iluminación studio, toggle color /
 *   relief / normal / emissive over the SAME sprite resource;
 *   moving the test light across two opposite slopes inverts
 *   which side is lit. The sprite revision (hash) does not move.
 * - AC3: paint a relief dab (draft), move the test light, try to
 *   leave (guard asks, Cancel keeps the edit), discard and
 *   reopen — the relief is back to the document original and the
 *   revision is untouched. Applying to a destination sprite
 *   without a material reports the typed limit.
 *
 * AC2 (service == illuminator-pack-set per pixel) is covered by
 * the Rust focal suite (`task774_service_maps_equal_cli_pack_…`).
 */
import { expect, test, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { openMenu } from "./helpers/canonical-ui";

const WASM_LOAD_TIMEOUT = 120_000;
const WIDTH = 16;
const HEIGHT = 8;

const CUSTOM_SCENE = {
  version: "0.1",
  scene_id: "task774-illumination-scene",
  name: "Task774 Illumination Scene",
  entities: [
    {
      id: "hero-sprite",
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
        // Destination sprite WITHOUT a material preset (AC3 limit).
        {
          type_id: "editor.Sprite2D",
          values: { asset: "hero.png" },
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
      typeof (window as any).__editorTest__?.get_illumination_studio ===
      "function",
    undefined,
    { timeout: WASM_LOAD_TIMEOUT },
  );
}

async function loadCustomScene(page: Page): Promise<void> {
  await page.evaluate((scene) => {
    (window as any).__editorTest__.load_scene_json(JSON.stringify(scene));
  }, CUSTOM_SCENE);
  await expect(
    page.locator('[data-testid="hierarchy-entity-hero-sprite"]'),
  ).toBeVisible({ timeout: 30_000 });
}

async function openIlluminationStudio(page: Page): Promise<void> {
  if (await page.locator('[data-testid="studio-window"]').isVisible()) {
    await page.locator('[data-testid="studio-back"]').click();
    await expect(page.locator('[data-testid="editor-shell"]')).toBeVisible({
      timeout: 30_000,
    });
  }
  const toolsMenu = await openMenu(page, "tools");
  await toolsMenu
    .locator('[data-testid="menu-item-illumination-studio"]')
    .click();
  await expect(page.locator('[data-testid="studio-window"]')).toBeVisible({
    timeout: 30_000,
  });
  await expect(page.locator('[data-testid="studio-window"]')).toHaveAttribute(
    "data-studio",
    "illumination",
  );
  await expect(
    page.locator('[data-testid="illumination-studio-panel"]'),
  ).toBeVisible({ timeout: 30_000 });
  await expect(page.locator('[data-testid="illumination-canvas"]')).toBeVisible(
    { timeout: 30_000 },
  );
}

/**
 * Create the ridge sprite through the Rust bridge: every column a
 * constant grey rising to a central plateau then falling, so the
 * left slope (x=3, grey 108) and the right slope (x=12, grey 108)
 * are mirror images with equal albedo and opposite normals.
 */
async function createRidgeSprite(page: Page): Promise<string> {
  const revision = await page.evaluate(
    ({ w, h }) => {
      const api = (window as any).__editorTest__;
      const parse = (raw: unknown) =>
        typeof raw === "string" ? JSON.parse(raw) : raw;
      parse(api.sprite_studio_create(w, h, 12));
      for (let x = 0; x < w; x++) {
        const v = x < w / 2 ? x * 36 : (w - 1 - x) * 36;
        for (let y = 0; y < h; y++) {
          const res = parse(
            api.sprite_studio_paint(
              0,
              0,
              x,
              y,
              v,
              v,
              v,
              255,
              1,
              "square",
              false,
              false,
            ),
          );
          if (!res.ok) throw new Error(`ridge paint failed: ${res.error}`);
        }
      }
      return parse(api.get_sprite_studio()).revision as string;
    },
    { w: WIDTH, h: HEIGHT },
  );
  expect(revision).toBeTruthy();
  return revision;
}

async function spriteRevision(page: Page): Promise<string> {
  return page.evaluate(() => {
    const raw = (window as any).__editorTest__.get_sprite_studio();
    const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
    return parsed.revision as string;
  });
}

/** One canvas pixel [r,g,b,a] from the illumination canvas. */
async function canvasPixel(
  page: Page,
  x: number,
  y: number,
): Promise<number[]> {
  return page.evaluate(
    ({ x, y }) => {
      const canvas = document.querySelector<HTMLCanvasElement>(
        '[data-testid="illumination-canvas"]',
      );
      if (!canvas) throw new Error("illumination canvas missing");
      const ctx = canvas.getContext("2d");
      if (!ctx) throw new Error("2d context missing");
      return Array.from(ctx.getImageData(x, y, 1, 1).data);
    },
    { x, y },
  );
}

async function setLightSlider(
  page: Page,
  testId: string,
  value: number,
): Promise<void> {
  await page.locator(`[data-testid="${testId}"]`).evaluate((el, v) => {
    const input = el as HTMLInputElement;
    const setter = Object.getOwnPropertyDescriptor(
      window.HTMLInputElement.prototype,
      "value",
    )?.set;
    setter?.call(input, String(v));
    input.dispatchEvent(new Event("input", { bubbles: true }));
    input.dispatchEvent(new Event("change", { bubbles: true }));
  }, value);
}

async function clickCanvasCell(
  page: Page,
  x: number,
  y: number,
): Promise<void> {
  const box = await page
    .locator('[data-testid="illumination-canvas"]')
    .boundingBox();
  if (!box) throw new Error("canvas has no bounding box");
  await page.mouse.click(
    box.x + ((x + 0.5) / WIDTH) * box.width,
    box.y + ((y + 0.5) / HEIGHT) * box.height,
  );
}

test.describe("TASK-774 Iluminación a ventana completa", () => {
  test("AC1: alterna color/relieve/normales/emisión y la luz invierte el lado iluminado sin tocar la revisión", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await bootEditor(page);
    await loadCustomScene(page);
    const revisionBefore = await createRidgeSprite(page);

    await openIlluminationStudio(page);
    await expect(
      page.locator('[data-testid="illumination-axis-note"]'),
    ).toContainText("y crece hacia abajo");
    await expect(
      page.locator('[data-testid="illumination-view-lit"]'),
    ).toHaveAttribute("aria-pressed", "true");

    // Light from the left (direction TO the light points left):
    // the left slope faces it and must render brighter.
    await setLightSlider(page, "illumination-light-x", -80);
    await expect
      .poll(
        async () => {
          const left = (await canvasPixel(page, 3, 3))[0];
          const right = (await canvasPixel(page, 12, 3))[0];
          return left > right;
        },
        { timeout: 30_000 },
      )
      .toBe(true);

    // Light from the right inverts the lit side.
    await setLightSlider(page, "illumination-light-x", 80);
    await expect
      .poll(
        async () => {
          const left = (await canvasPixel(page, 3, 3))[0];
          const right = (await canvasPixel(page, 12, 3))[0];
          return right > left;
        },
        { timeout: 30_000 },
      )
      .toBe(true);

    // Moving the test light never dirtied the document.
    expect(await spriteRevision(page)).toBe(revisionBefore);

    // Color view: the painted greys verbatim.
    await page.locator('[data-testid="illumination-view-color"]').click();
    await expect(
      page.locator('[data-testid="illumination-canvas"]'),
    ).toHaveAttribute("data-view", "color");
    await expect(
      page.locator('[data-testid="illumination-view-color"]'),
    ).toHaveAttribute("aria-pressed", "true");
    await expect
      .poll(async () => canvasPixel(page, 3, 3), { timeout: 30_000 })
      .toEqual([108, 108, 108, 255]);
    await expect
      .poll(async () => canvasPixel(page, 12, 3))
      .toEqual([108, 108, 108, 255]);

    // Relief view: linear-luminance heights (dark grey column is
    // near black, the crest is bright) — a display encoding of
    // the same field, clearly different from color bytes.
    await page.locator('[data-testid="illumination-view-relief"]').click();
    await expect(
      page.locator('[data-testid="illumination-canvas"]'),
    ).toHaveAttribute("data-view", "relief");
    const reliefLow = await canvasPixel(page, 0, 3);
    const reliefCrest = await canvasPixel(page, 7, 3);
    expect(reliefLow[0]).toBeLessThan(20);
    expect(reliefCrest[0]).toBeGreaterThan(200);
    expect(reliefCrest[0]).toBe(reliefCrest[1]);

    // Normal view (OpenGL): left slope R<128, right slope R>128.
    await page.locator('[data-testid="illumination-view-normal"]').click();
    await expect(
      page.locator('[data-testid="illumination-canvas"]'),
    ).toHaveAttribute("data-view", "normal");
    const normalLeft = await canvasPixel(page, 3, 3);
    const normalRight = await canvasPixel(page, 12, 3);
    expect(normalLeft[0]).toBeLessThan(128);
    expect(normalRight[0]).toBeGreaterThan(128);

    // Emissive view: the service-generated black emission map
    // (alpha 0 = never painted, per the EmissiveLayer contract).
    await page.locator('[data-testid="illumination-view-emissive"]').click();
    await expect(
      page.locator('[data-testid="illumination-canvas"]'),
    ).toHaveAttribute("data-view", "emissive");
    await expect
      .poll(async () => canvasPixel(page, 7, 3))
      .toEqual([0, 0, 0, 0]);

    // Back to the lit view; revision still untouched.
    await page.locator('[data-testid="illumination-view-lit"]').click();
    expect(await spriteRevision(page)).toBe(revisionBefore);
    expect(pageErrors).toEqual([]);
  });

  test("AC3: editar relieve, cancelar la salida, descartar y reabrir deja el documento intacto; destino sin material informa el límite", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await bootEditor(page);
    await loadCustomScene(page);
    const revisionBefore = await createRidgeSprite(page);

    await openIlluminationStudio(page);
    await page.locator('[data-testid="illumination-view-relief"]').click();
    await expect
      .poll(async () => canvasPixel(page, 0, 3))
      .toEqual([0, 0, 0, 255]);

    // Move the test light (must not dirty anything)…
    await setLightSlider(page, "illumination-light-x", -80);
    expect(await spriteRevision(page)).toBe(revisionBefore);

    // …then paint a relief dab on the dark column: draft only.
    await clickCanvasCell(page, 0, 3);
    await expect
      .poll(async () => (await canvasPixel(page, 0, 3))[0], { timeout: 30_000 })
      .toBeGreaterThan(40);
    await expect(
      page.locator('[data-testid="studio-draft-dirty"]'),
    ).toBeVisible();
    expect(await spriteRevision(page)).toBe(revisionBefore);

    // Trying to leave asks first; Cancel keeps the session + edit.
    await page.locator('[data-testid="studio-back"]').click();
    await expect(page.locator('[data-testid="confirm-dialog"]')).toBeVisible({
      timeout: 30_000,
    });
    await page.locator('[data-testid="confirm-dialog-cancel-btn"]').click();
    await expect(page.locator('[data-testid="studio-window"]')).toBeVisible();
    const keptPixel = await canvasPixel(page, 0, 3);
    expect(keptPixel[0]).toBeGreaterThan(40);

    // Discard and leave; reopening regenerates from the document.
    await page.locator('[data-testid="studio-back"]').click();
    await expect(page.locator('[data-testid="confirm-dialog"]')).toBeVisible({
      timeout: 30_000,
    });
    await page.locator('[data-testid="confirm-dialog-confirm-btn"]').click();
    await expect(page.locator('[data-testid="editor-shell"]')).toBeVisible({
      timeout: 30_000,
    });

    await openIlluminationStudio(page);
    await page.locator('[data-testid="illumination-view-relief"]').click();
    await expect
      .poll(async () => canvasPixel(page, 0, 3), { timeout: 30_000 })
      .toEqual([0, 0, 0, 255]);
    expect(await spriteRevision(page)).toBe(revisionBefore);

    // Destination without material: typed limit, shown verbatim.
    await expect(
      page.locator('[data-testid="illumination-destination"]'),
    ).toBeVisible({ timeout: 30_000 });
    await page.locator('[data-testid="illumination-apply"]').click();
    const status = page.locator('[data-testid="illumination-apply-status"]');
    await expect(status).toBeVisible({ timeout: 30_000 });
    await expect(status).toHaveAttribute(
      "data-code",
      "destination_without_material",
    );
    await expect(status).toContainText("has no material");
    expect(await spriteRevision(page)).toBe(revisionBefore);
    expect(pageErrors).toEqual([]);
  });
});
