import { test, expect, type Page, type Locator } from "@playwright/test";
import { PNG } from "pngjs";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task168-persisted-edge-visible (TASK-168) — during a connect drag
 * the preview line was seen between handles, but after dropping,
 * the persisted edge stroke was not distinguishable on the logic
 * canvas (TASK-165/163/156), even though the DOM held
 * `.react-flow__edge` and `get_logic_graph` asserted the edge.
 *
 * Two defects compounded (both verified before the fix):
 * 1. Paint: XYFlow 12.11 renders one bare `<svg>` per edge inside
 *    the 0x0 `.react-flow__edges` layer with no size, and the
 *    global reset (`svg { max-width: 100% }`) caps its used width
 *    at 0 — persisted edges never painted at all. The drag
 *    preview paints because its svg carries explicit pane
 *    width/height. Fixed in styles.css (edges layer inset + cap
 *    lifted for edge svgs only).
 * 2. Contrast: with no explicit style the persisted stroke fell
 *    back to the XYFlow default `#b1b1b7` at 1px on the `#f5f5f5`
 *    pane. Fixed in LogicGraphEditor (`#555555`, 2px).
 *
 * This spec connects two nodes with a real-mouse drag (TASK-165
 * technique) and asserts the PERSISTED edge after the drop:
 * geometry (path spans the node gap), paint style (opaque, at
 * least 2px, mid-dark), actual painted pixels in a screenshot
 * clip around the edge (pngjs pixel count near the stroke
 * colour), and unchanged bridge semantics. The same checks
 * repeat after a real reload (OPFS replay restore).
 *
 * Config: playwright.task168.config.ts (port 53168).
 * Evidence: /tmp/ux-fix-168/task168-{during-drag,after-drop,after-reload}.png
 * Logged measurements: TASK168[edge-visibility|edge-paint] JSON.
 */

const WASM_LOAD_TIMEOUT = 120_000;
const EVIDENCE_DIR = "/tmp/ux-fix-168";

function log168(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK168[${name}] ` + JSON.stringify(data));
}

async function bootToEditor(page: Page): Promise<void> {
  // Cold worktrees build the WASM glue inside the Vite server on
  // startup; retry navigation until the shell renders (TASK-165).
  let booted = false;
  for (let attempt = 0; attempt < 4 && !booted; attempt++) {
    await page.goto("/?skip-welcome=1");
    try {
      await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
        timeout: 30_000,
      });
      booted = true;
    } catch {
      log168("boot-retry", { attempt });
    }
  }
  expect(booted, "editor shell never rendered (cold WASM build?)").toBe(true);
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  // Second navigation mirrors the TASK-163/165 double-boot settle.
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.waitForFunction(
    () =>
      typeof (window as any).__editorTest__.get_logic_graph === "function" &&
      typeof (window as any).__editorTest__.dispatch_logic_command === "function",
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.waitForTimeout(1500);
}

async function bridgeGraph(page: Page): Promise<any> {
  return page.evaluate(() => {
    const raw = (window as any).__editorTest__.get_logic_graph();
    return typeof raw === "string" ? JSON.parse(raw) : raw;
  });
}

async function enterBlankLogicGraph(page: Page): Promise<void> {
  await page.evaluate(() => (window as any).__setEditorMode?.("logic"));
  await page
    .locator('[data-testid="recipe-picker"]')
    .waitFor({ state: "visible", timeout: 30_000 });
  await page.locator('[data-testid="recipe-blank-btn"]').click();
  await page
    .locator('[data-testid="logic-palette-item-sensor.key_pressed"]')
    .waitFor({ state: "visible", timeout: 30_000 });
}

/** Center of a React Flow handle inside the nth rendered node. */
async function handleCenter(
  page: Page,
  nodeIndex: number,
  handleId: string,
): Promise<{ x: number; y: number }> {
  const handle: Locator = page
    .locator(".react-flow__node")
    .nth(nodeIndex)
    .locator(`[data-handleid="${handleId}"]`);
  await handle.waitFor({ state: "visible", timeout: 15_000 });
  await handle.scrollIntoViewIfNeeded();
  await expect
    .poll(async () => (await handle.boundingBox()) !== null, {
      timeout: 15_000,
    })
    .toBe(true);
  const box = await handle.boundingBox();
  expect(box, `handle ${handleId} on node ${nodeIndex} has a box`).toBeTruthy();
  return { x: box!.x + box!.width / 2, y: box!.y + box!.height / 2 };
}

/** Real-mouse drag from one node's handle to another node's handle. */
async function dragConnect(
  page: Page,
  fromNode: number,
  fromHandle: string,
  toNode: number,
  toHandle: string,
  duringScreenshot?: string,
): Promise<void> {
  const src = await handleCenter(page, fromNode, fromHandle);
  const dst = await handleCenter(page, toNode, toHandle);
  log168("drag", { fromNode, fromHandle, toNode, toHandle, src, dst });
  await page.mouse.move(src.x, src.y);
  await page.mouse.down();
  await page.mouse.move(dst.x, dst.y, { steps: 25 });
  await expect
    .poll(
      async () => (await page.locator(".react-flow__connection-path").count()) > 0,
      { timeout: 5_000 },
    )
    .toBe(true);
  if (duringScreenshot) {
    await page.screenshot({ path: duringScreenshot });
  }
  await page.mouse.up();
}

interface EdgeVisibility {
  stroke: string;
  strokeWidth: number;
  opacity: string;
  pathLength: number;
  meanChannel: number;
  boxX: number;
  boxY: number;
  boxWidth: number;
  boxHeight: number;
}

/** Measured paint + geometry of the first persisted edge path. */
async function measurePersistedEdge(page: Page): Promise<EdgeVisibility> {
  const path = page.locator(".react-flow__edge .react-flow__edge-path").first();
  await path.waitFor({ state: "attached", timeout: 15_000 });
  const box = await path.boundingBox();
  expect(box, "persisted edge path has a bounding box").toBeTruthy();
  const paint = await path.evaluate((el) => {
    const cs = getComputedStyle(el);
    const svgPath = el as unknown as SVGPathElement;
    let pathLength = 0;
    try {
      pathLength = svgPath.getTotalLength();
    } catch {
      pathLength = 0;
    }
    return {
      stroke: cs.stroke,
      strokeWidth: Number.parseFloat(cs.strokeWidth),
      opacity: cs.opacity,
      pathLength,
    };
  });
  const channels = paint.stroke.match(/[\d.]+/g)?.map(Number) ?? [];
  const meanChannel =
    channels.length >= 3
      ? (channels[0] + channels[1] + channels[2]) / 3 / 255
      : 1;
  const measured: EdgeVisibility = {
    ...paint,
    meanChannel,
    boxX: box!.x,
    boxY: box!.y,
    boxWidth: box!.width,
    boxHeight: box!.height,
  };
  log168("edge-visibility", { ...measured });
  return measured;
}

/**
 * "Visible" paint/style: real geometry spanning the node gap plus
 * an opaque stroke that reads against the light pane — at least
 * 2px wide and mid-dark (mean RGB channel at most half of full
 * white). The XYFlow default (1px `#b1b1b7`, mean channel ~0.71
 * on a `#f5f5f5` pane) fails width and darkness both.
 */
function expectEdgeVisible(measured: EdgeVisibility, where: string): void {
  expect(measured.pathLength, `${where}: edge path length`).toBeGreaterThan(50);
  expect(measured.boxWidth, `${where}: edge bounding-box width`).toBeGreaterThan(40);
  expect(measured.stroke, `${where}: edge stroke must not be transparent`).not.toBe(
    "transparent",
  );
  expect(measured.opacity, `${where}: edge opacity`).not.toBe("0");
  expect(measured.strokeWidth, `${where}: edge stroke width`).toBeGreaterThanOrEqual(2);
  expect(
    measured.meanChannel,
    `${where}: edge stroke darkness (mean RGB / 255)`,
  ).toBeLessThanOrEqual(0.5);
}

/**
 * "Visible" raster: screenshot pixels actually painted near the
 * persisted stroke colour (`#555555` = 85) inside a padded clip
 * around the edge box. Node borders (#999), handles (#1a192b)
 * and pane dots (#91919a) fall outside the ±45 channel band, so
 * the count measures the edge stroke itself. Before the fix the
 * count is 0: the edge svg's used width was 0 (TASK-168).
 */
async function expectEdgePainted(
  page: Page,
  measured: EdgeVisibility,
  where: string,
): Promise<void> {
  const clip = {
    x: Math.max(0, measured.boxX - 4),
    y: Math.max(0, measured.boxY - 6),
    width: measured.boxWidth + 8,
    height: Math.max(measured.boxHeight + 12, 24),
  };
  const png = PNG.sync.read(await page.screenshot({ clip }));
  let dark = 0;
  for (let i = 0; i < png.data.length; i += 4) {
    if (
      Math.abs(png.data[i] - 85) <= 45 &&
      Math.abs(png.data[i + 1] - 85) <= 45 &&
      Math.abs(png.data[i + 2] - 85) <= 45
    ) {
      dark++;
    }
  }
  log168("edge-paint", { where, darkPixels: dark, clip });
  expect(dark, `${where}: painted stroke pixels near #555555`).toBeGreaterThan(50);
}

test.describe("TASK-168 persisted logic edge is visible after drop", () => {
  test("real drag connects, persisted edge paints visibly, survives reload", async ({
    page,
  }) => {
    test.setTimeout(600_000);

    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await bootToEditor(page);
    await enterBlankLogicGraph(page);

    // Fresh graph from zero by GUI: both nodes by palette click only.
    await page
      .locator('[data-testid="logic-palette-item-sensor.key_pressed"]')
      .click();
    await expect(page.locator(".react-flow__node")).toHaveCount(1, {
      timeout: 15_000,
    });
    await page
      .locator('[data-testid="logic-palette-item-actuator.translate"]')
      .click();
    await expect(page.locator(".react-flow__node")).toHaveCount(2, {
      timeout: 15_000,
    });

    const before = await bridgeGraph(page);
    const sensorId = before.nodes.find(
      (n: any) => n.node_type_id === "sensor.key_pressed",
    ).node_id;
    const actuatorId = before.nodes.find(
      (n: any) => n.node_type_id === "actuator.translate",
    ).node_id;
    expect(before.edges, "fresh graph starts with no edges").toEqual([]);

    // The gesture: real-mouse drag handle to handle, preview polled.
    await dragConnect(
      page,
      0,
      "pressed",
      1,
      "trigger",
      `${EVIDENCE_DIR}/task168-during-drag.png`,
    );
    await expect(page.locator(".react-flow__edge")).toHaveCount(1, {
      timeout: 15_000,
    });
    await expect(page.locator('[data-testid="logic-graph-error"]')).toHaveCount(
      0,
    );
    const connected = await bridgeGraph(page);
    expect(connected.edges).toEqual([
      expect.objectContaining({
        from_node: sensorId,
        from_port: "pressed",
        to_node: actuatorId,
        to_port: "trigger",
      }),
    ]);
    log168("connected", { edges: connected.edges });

    // The TASK-168 question: is the persisted stroke visible now?
    // Screenshot BEFORE the visibility assertions so a failing run
    // still leaves visual evidence of the persisted edge state.
    const afterDrop = await measurePersistedEdge(page);
    await page.screenshot({ path: `${EVIDENCE_DIR}/task168-after-drop.png` });
    expectEdgeVisible(afterDrop, "after drop");
    await expectEdgePainted(page, afterDrop, "after drop");

    // Persistence: reload restores the edge; it must paint visibly too.
    await page.reload();
    await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
      timeout: WASM_LOAD_TIMEOUT,
    });
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    await page.waitForFunction(
      () => typeof (window as any).__editorTest__.get_logic_graph === "function",
      { timeout: WASM_LOAD_TIMEOUT },
    );
    await page.waitForTimeout(1500);
    await enterBlankLogicGraph(page);
    await expect(page.locator(".react-flow__node")).toHaveCount(2, {
      timeout: 15_000,
    });
    await expect(page.locator(".react-flow__edge")).toHaveCount(1, {
      timeout: 15_000,
    });
    const afterReloadGraph = await bridgeGraph(page);
    expect(afterReloadGraph.edges).toEqual([
      expect.objectContaining({
        from_node: sensorId,
        from_port: "pressed",
        to_node: actuatorId,
        to_port: "trigger",
      }),
    ]);
    const afterReload = await measurePersistedEdge(page);
    await page.screenshot({ path: `${EVIDENCE_DIR}/task168-after-reload.png` });
    expectEdgeVisible(afterReload, "after reload");
    await expectEdgePainted(page, afterReload, "after reload");

    expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);
  });
});
