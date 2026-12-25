import { test, expect } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

const WASM_LOAD_TIMEOUT = 120_000;

/**
 * TASK-167: Space+drag pans the Edit canvas viewport with a real mouse.
 *
 * useCanvasViewport listened to mousedown/mousemove on
 * `.canvas-container`, but winit preventDefaults pointerdown at the
 * Bevy WASM canvas, which suppresses the compatibility mouse events
 * entirely (probe-verified in TASK-157 for entity drag). This spec
 * reproduces the journey with real mouse input only: Space held +
 * drag over the canvas must move the `.canvas-transform` pan by the
 * drag delta, and the same drag without Space (empty canvas, so no
 * entity drag applies) must leave the pan untouched.
 */

async function canvasGeometry(page: any) {
  return page.evaluate(() => {
    const container = document.querySelector(".canvas-container");
    const transformEl = document.querySelector(".canvas-transform");
    const r = container?.getBoundingClientRect();
    const style = transformEl?.getAttribute("style") ?? "";
    const m =
      /translate\((-?[\d.]+)px,\s*(-?[\d.]+)px\)\s*scale\((-?[\d.]+)\)/.exec(
        style
      );
    return {
      left: r?.left ?? 0,
      top: r?.top ?? 0,
      width: r?.width ?? 0,
      height: r?.height ?? 0,
      panX: m ? Number(m[1]) : 0,
      panY: m ? Number(m[2]) : 0,
      zoom: m ? Number(m[3]) : 1,
      panReady: container?.classList.contains("pan-ready") ?? false,
    };
  });
}

test.describe("TASK-167 Space pan on the Edit canvas", () => {
  test("Space+drag pans the viewport; plain drag on empty canvas does not", async ({
    page,
  }) => {
    await page.goto("/?skip-welcome=1&skip-onboarding=1");
    await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
      timeout: WASM_LOAD_TIMEOUT,
    });
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    await page.waitForFunction(
      () =>
        typeof (window as any).__editorTest__.load_scene_json === "function" &&
        typeof (window as any).__editorTest__.get_scene_snapshot === "function",
      { timeout: WASM_LOAD_TIMEOUT }
    );

    // Empty scene: no entity can intercept the plain-drag control.
    await page.evaluate(() =>
      (window as any).__editorTest__.load_scene_json(
        JSON.stringify({
          version: "0.1",
          scene_id: "task167-pan",
          name: "Task167 Pan",
          entities: [],
        })
      )
    );
    await page.waitForTimeout(800);

    const initial = await canvasGeometry(page);
    console.log("TASK167 initial geometry", JSON.stringify(initial));
    expect(initial.width).toBeGreaterThan(0);
    expect(initial.height).toBeGreaterThan(0);

    const cx = initial.left + initial.width / 2;
    const cy = initial.top + initial.height / 2;

    await page.screenshot({ path: "/tmp/ux-fix-167/before-pan.png" });

    // Control: plain drag on empty canvas must NOT pan.
    await page.mouse.move(cx, cy);
    await page.mouse.down();
    await page.mouse.move(cx + 60, cy + 40, { steps: 8 });
    await page.mouse.up();
    await page.waitForTimeout(400);
    const afterPlain = await canvasGeometry(page);
    console.log("TASK167 after plain drag", JSON.stringify(afterPlain));
    expect(Math.abs(afterPlain.panX - initial.panX)).toBeLessThan(1);
    expect(Math.abs(afterPlain.panY - initial.panY)).toBeLessThan(1);

    // Behaviour under test: hold Space, drag +120/+80 with the mouse.
    await page.keyboard.down("Space");
    await page.waitForTimeout(300);
    const held = await canvasGeometry(page);
    console.log("TASK167 space held", JSON.stringify(held));
    expect(held.panReady).toBe(true);

    await page.mouse.move(cx, cy);
    await page.mouse.down();
    await page.mouse.move(cx + 120, cy + 80, { steps: 12 });
    await page.mouse.up();
    await page.keyboard.up("Space");

    const expected = { panX: initial.panX + 120, panY: initial.panY + 80 };
    await expect
      .poll(
        async () => {
          const g = await canvasGeometry(page);
          return (
            Math.abs(g.panX - expected.panX) < 1 &&
            Math.abs(g.panY - expected.panY) < 1 &&
            Math.abs(g.zoom - initial.zoom) < 0.001
          );
        },
        {
          timeout: 15_000,
          message: `Space+drag panned viewport to ${JSON.stringify(expected)}`,
        }
      )
      .toBe(true);

    const after = await canvasGeometry(page);
    console.log("TASK167 after space drag", JSON.stringify(after));
    await page.screenshot({ path: "/tmp/ux-fix-167/after-pan.png" });
    expect(after.panReady).toBe(false);
  });
});
