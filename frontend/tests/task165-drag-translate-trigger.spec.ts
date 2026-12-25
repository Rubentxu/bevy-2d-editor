import { test, expect, type Page, type Locator } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task165-drag-translate-trigger (TASK-165, derivado D-T4 del spike
 * TASK-159, criterio falsable F6) — spec fresca e independiente del
 * gesto de drag: desde un grafo en blanco creado por la GUI, añade
 * `sensor.key_pressed` y `actuator.translate` ("Set Position", tras
 * TASK-163) desde la paleta por clic y arrastra con el ratón real el
 * handle derecho `pressed` del sensor hasta el handle izquierdo
 * `trigger` del actuador. Asevera la arista creada con endpoints
 * exactos vía el bridge (`get_logic_graph`).
 *
 * TASK-163 ya cubrió la autoría (campos x/y, siembra, persistencia);
 * esta spec no repite eso: solo el gesto de conexión sobre el handle
 * `trigger`, más la desconexión por la vía implementada en el
 * producto (botón de la toolbar, técnica TASK-81) y la persistencia
 * tras reload que pide F6. El spike no prescribe desconexión por
 * arrastre inverso y el producto no la implementa (sin `onReconnect`;
 * los removes de arista se filtran en `onEdgesChange`), así que no se
 * asevera un gesto inexistente: se desconecta por la toolbar.
 *
 * Técnica de drag reutilizada (receta del spike
 * `/tmp/ux-fix-159/drag-connect-recipe.ts.txt`, versión poll de
 * TASK-73): handles por `[data-handleid]` dentro del nodo nth,
 * `waitFor` visible + `scrollIntoViewIfNeeded` + poll de
 * `boundingBox`, `page.mouse.move/down/move({steps:25})`, poll hasta
 * `.react-flow__connection-path` > 0 antes de soltar. Nunca centros
 * de nodo, nunca eventos DOM sintéticos, nunca `dragTo()`.
 *
 * Config: playwright.task165.config.ts (port 53165).
 * Evidencia visual: /tmp/ux-fix-165/task165-{before,during,after}-*.png
 */

const WASM_LOAD_TIMEOUT = 120_000;
const EVIDENCE_DIR = "/tmp/ux-fix-165";

function log165(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK165[${name}] ` + JSON.stringify(data));
}

async function bootToEditor(page: Page): Promise<void> {
  // Cold worktrees build the WASM glue inside the Vite server on
  // startup and that compile can outlast a single page load (the
  // first TASK-165 run died here: no topbar within 120 s while
  // wasm-pack was still compiling). Retry the navigation until the
  // app shell renders instead of failing the gesture spec on a
  // cold-start race.
  let booted = false;
  for (let attempt = 0; attempt < 4 && !booted; attempt++) {
    await page.goto("/?skip-welcome=1");
    try {
      await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
        timeout: 30_000,
      });
      booted = true;
    } catch {
      log165("boot-retry", { attempt });
    }
  }
  expect(booted, "editor shell never rendered (cold WASM build?)").toBe(true);
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  // Second navigation mirrors the TASK-163/81 double-boot settle: a
  // late WASM reload can briefly drop the bridge on a cold server.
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

/**
 * Real-mouse drag from one node's handle to another node's handle.
 * Polls for the React Flow connection preview before dropping and,
 * when `duringScreenshot` is given, captures the in-flight drag.
 */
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
  log165("drag", { fromNode, fromHandle, toNode, toHandle, src, dst });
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

/**
 * Click the first edge at its bounding-box center (TASK-81 technique):
 * the interaction stroke has opacity 0, so a locator click never
 * lands; a real mouse click at the geometry center hits the wide
 * transparent stroke React Flow listens on.
 */
async function clickFirstEdge(page: Page): Promise<void> {
  const interaction = page.locator(".react-flow__edge-interaction").first();
  await interaction.waitFor({ state: "attached", timeout: 15_000 });
  const box = await interaction.boundingBox();
  expect(box, "edge interaction path has a box").toBeTruthy();
  await page.mouse.click(box!.x + box!.width / 2, box!.y + box!.height / 2);
  await expect(
    page.locator('[data-testid="logic-disconnect-edge-btn"]'),
  ).toBeVisible({ timeout: 15_000 });
}

test.describe("TASK-165 fresh drag to the translate trigger handle", () => {
  test("drag sensor.pressed -> translate.trigger, assert edge, disconnect, reconnect, persist", async ({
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
    await expect(
      page.locator('[data-testid="logic-node-inspector-title"]'),
    ).toContainText("Set Position", { timeout: 15_000 });

    const before = await bridgeGraph(page);
    const sensorId = before.nodes.find(
      (n: any) => n.node_type_id === "sensor.key_pressed",
    ).node_id;
    const actuatorId = before.nodes.find(
      (n: any) => n.node_type_id === "actuator.translate",
    ).node_id;
    expect(before.edges, "fresh graph starts with no edges").toEqual([]);
    log165("before-drag", { sensorId, actuatorId, edges: before.edges });
    await page.screenshot({
      path: `${EVIDENCE_DIR}/task165-before-drag.png`,
    });

    // The gesture under test: real-mouse drag handle to handle.
    await dragConnect(
      page,
      0,
      "pressed",
      1,
      "trigger",
      `${EVIDENCE_DIR}/task165-during-drag.png`,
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
    log165("connected", { edges: connected.edges });
    await page.screenshot({
      path: `${EVIDENCE_DIR}/task165-after-drag.png`,
    });

    // Disconnect through the implemented toolbar path (TASK-81).
    await clickFirstEdge(page);
    await expect(
      page.locator('[data-testid="logic-selected-edge"]'),
    ).toContainText("pressed");
    await page.locator('[data-testid="logic-disconnect-edge-btn"]').click();
    await expect(page.locator(".react-flow__edge")).toHaveCount(0, {
      timeout: 15_000,
    });
    await expect
      .poll(async () => (await bridgeGraph(page)).edges, { timeout: 15_000 })
      .toHaveLength(0);
    await expect(page.locator('[data-testid="logic-graph-error"]')).toHaveCount(
      0,
    );
    log165("disconnected", { edges: (await bridgeGraph(page)).edges });
    await page.screenshot({
      path: `${EVIDENCE_DIR}/task165-after-disconnect.png`,
    });

    // Reconnect with the same real drag; endpoints must be identical.
    await dragConnect(page, 0, "pressed", 1, "trigger");
    await expect(page.locator(".react-flow__edge")).toHaveCount(1, {
      timeout: 15_000,
    });
    const reconnected = await bridgeGraph(page);
    expect(reconnected.edges).toEqual([
      expect.objectContaining({
        from_node: sensorId,
        from_port: "pressed",
        to_node: actuatorId,
        to_port: "trigger",
      }),
    ]);
    log165("reconnected", { edges: reconnected.edges });
    await page.screenshot({
      path: `${EVIDENCE_DIR}/task165-after-reconnect.png`,
    });

    // F6 persistence: a real reload restores the edge with the same
    // endpoints through the blank-graph flow (OPFS body replay).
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
    const afterReload = await bridgeGraph(page);
    expect(afterReload.edges).toEqual([
      expect.objectContaining({
        from_node: sensorId,
        from_port: "pressed",
        to_node: actuatorId,
        to_port: "trigger",
      }),
    ]);
    log165("after-reload", {
      nodes: afterReload.nodes.map((n: any) => n.node_type_id),
      edges: afterReload.edges,
    });
    await page.screenshot({
      path: `${EVIDENCE_DIR}/task165-after-reload.png`,
    });

    expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);
  });
});
