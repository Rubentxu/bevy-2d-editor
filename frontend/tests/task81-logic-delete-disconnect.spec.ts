import { test, expect, type Page, type Locator } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task81-logic-delete-disconnect (TASK-81) — real node deletion and edge
 * disconnection in the logic graph editor.
 *
 * The model already implemented RemoveNode / DisconnectPorts with
 * inverses, but the frontend never dispatched them: Supr only removed
 * the node from local React Flow state and it reappeared on resync.
 * This spec authors graph content only through the UI (palette buttons
 * + a real handle drag, TASK-67 pattern), then:
 *
 * - AC2: disconnects the edge via the toolbar button, undoes (edge
 *   back), disconnects via the Delete key, undoes again.
 * - AC1: deletes the actuator via the inspector button, undoes (node
 *   back — the model's RemoveNode inverse restores the node, not its
 *   incident edges), reconnects, disconnects again, then deletes the
 *   sensor via the Delete key.
 * - AC1+AC2 across reload: page.reload(), re-enter logic mode, and the
 *   blank-graph flow restores the persisted body (dispatch persists
 *   the OPFS body; create replays it) — exactly the actuator node, no
 *   edges. Bridge state (`get_logic_graph`) is asserted at every step,
 *   so a local-only canvas removal cannot pass.
 * - AC3: a bridge-level open failure (stubbed `open_logic_graph_asset`
 *   throw, the exact seam the UI consumes) surfaces in the visible
 *   role="alert" banner while the recipe picker stays up. The backend
 *   has no reachable failure path for a listed entry (listed entries
 *   always have a body), so the failure is injected at the boundary;
 *   the catch/banner handling under test is the real product code.
 *
 * Config: playwright.task81.config.ts (port 5264).
 */

const WASM_LOAD_TIMEOUT = 120_000;

function log81(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK81[${name}] ` + JSON.stringify(data));
}

async function bootToEditor(page: Page): Promise<void> {
  for (let i = 0; i < 2; i++) {
    await page.goto("/?skip-welcome=1");
    await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
      timeout: WASM_LOAD_TIMEOUT,
    });
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  }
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
  await page.waitForTimeout(300);
  const box = await handle.boundingBox();
  expect(box, `handle ${handleId} on node ${nodeIndex} has a box`).toBeTruthy();
  return { x: box!.x + box!.width / 2, y: box!.y + box!.height / 2 };
}

/** Drag from one node's handle to another node's handle (real mouse path). */
async function dragConnect(
  page: Page,
  fromNode: number,
  fromHandle: string,
  toNode: number,
  toHandle: string,
): Promise<void> {
  const src = await handleCenter(page, fromNode, fromHandle);
  const dst = await handleCenter(page, toNode, toHandle);
  log81("drag", { fromNode, fromHandle, toNode, toHandle, src, dst });
  await page.mouse.move(src.x, src.y);
  await page.mouse.down();
  await page.mouse.move(dst.x, dst.y, { steps: 25 });
  await page.waitForTimeout(500);
  await page.mouse.up();
}

/**
 * Click the first edge at its bounding-box center. The interaction
 * stroke has opacity 0, so Playwright treats the path as not visible
 * and a locator click never lands; a real mouse click at the geometry
 * center hits the 20px-wide transparent stroke React Flow listens on.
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

test.describe("TASK-81 logic node delete / edge disconnect", () => {
  test("delete node and disconnect edge dispatch, undo, and persist across reload", async ({
    page,
  }) => {
    test.setTimeout(600_000);

    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await bootToEditor(page);

    // Logic mode: blank graph via the recipe picker (real button).
    await page.evaluate(() => (window as any).__setEditorMode?.("logic"));
    await page
      .locator('[data-testid="recipe-picker"]')
      .waitFor({ state: "visible", timeout: 30_000 });
    await page.locator('[data-testid="recipe-blank-btn"]').click();
    await page
      .locator('[data-testid="logic-palette-item-sensor.animation_marker"]')
      .waitFor({ state: "visible", timeout: 30_000 });
    await expect(page.locator('[data-testid="logic-graph-error"]')).toHaveCount(
      0,
    );

    // Author sensor + actuator through the palette (real clicks).
    await page
      .locator('[data-testid="logic-palette-item-sensor.animation_marker"]')
      .click();
    await expect(page.locator(".react-flow__node")).toHaveCount(1, {
      timeout: 15_000,
    });
    await page
      .locator('[data-testid="logic-palette-item-actuator.set_animation"]')
      .click();
    await expect(page.locator(".react-flow__node")).toHaveCount(2, {
      timeout: 15_000,
    });
    expect((await bridgeGraph(page)).nodes).toHaveLength(2);

    // Real connect: sensor.fired -> actuator.trigger.
    await dragConnect(page, 0, "fired", 1, "trigger");
    await expect(page.locator(".react-flow__edge")).toHaveCount(1, {
      timeout: 15_000,
    });
    const connected = await bridgeGraph(page);
    expect(connected.edges).toEqual([
      expect.objectContaining({ from_port: "fired", to_port: "trigger" }),
    ]);
    log81("connected", { edges: connected.edges });

    // AC2: disconnect via the toolbar button (edge click selects it).
    await clickFirstEdge(page);
    await expect(
      page.locator('[data-testid="logic-selected-edge"]'),
    ).toContainText("fired");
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

    // AC2: undo restores the disconnected edge.
    await expect(page.locator('[data-testid="logic-undo-btn"]')).toBeEnabled({
      timeout: 15_000,
    });
    await page.locator('[data-testid="logic-undo-btn"]').click();
    await expect(page.locator(".react-flow__edge")).toHaveCount(1, {
      timeout: 15_000,
    });
    await expect
      .poll(async () => (await bridgeGraph(page)).edges, { timeout: 15_000 })
      .toHaveLength(1);

    // AC2 keyboard path: select the edge, Delete disconnects it.
    await clickFirstEdge(page);
    await page.keyboard.press("Delete");
    await expect(page.locator(".react-flow__edge")).toHaveCount(0, {
      timeout: 15_000,
    });
    await expect
      .poll(async () => (await bridgeGraph(page)).edges, { timeout: 15_000 })
      .toHaveLength(0);

    // Undo (button) restores it again.
    await page.locator('[data-testid="logic-undo-btn"]').click();
    await expect(page.locator(".react-flow__edge")).toHaveCount(1, {
      timeout: 15_000,
    });

    // AC1: select the actuator and delete it via the inspector button.
    await page.locator(".react-flow__node").nth(1).click();
    await expect(
      page.locator('[data-testid="logic-node-inspector-title"]'),
    ).toContainText("Set Animation", { timeout: 15_000 });
    await page.locator('[data-testid="logic-delete-node-btn"]').click();
    await expect(page.locator(".react-flow__node")).toHaveCount(1, {
      timeout: 15_000,
    });
    const afterDelete = await bridgeGraph(page);
    expect(afterDelete.nodes).toHaveLength(1);
    expect(afterDelete.nodes[0].node_type_id).toBe("sensor.animation_marker");
    // RemoveNode also drops incident edges in the model.
    expect(afterDelete.edges).toHaveLength(0);
    log81("actuator-deleted", { nodes: afterDelete.nodes.length });

    // AC1/AC2: undo restores the deleted node (edges stay gone — the
    // model inverse of RemoveNode is AddNode without edges).
    await page.locator('[data-testid="logic-undo-btn"]').click();
    await expect(page.locator(".react-flow__node")).toHaveCount(2, {
      timeout: 15_000,
    });
    const afterUndo = await bridgeGraph(page);
    expect(afterUndo.nodes).toHaveLength(2);
    expect(afterUndo.edges).toHaveLength(0);

    // Reconnect so the reload assertions cover a disconnected edge on a
    // surviving node pair, then disconnect again via the button.
    await dragConnect(page, 0, "fired", 1, "trigger");
    await expect(page.locator(".react-flow__edge")).toHaveCount(1, {
      timeout: 15_000,
    });
    await clickFirstEdge(page);
    await page.locator('[data-testid="logic-disconnect-edge-btn"]').click();
    await expect
      .poll(async () => (await bridgeGraph(page)).edges, { timeout: 15_000 })
      .toHaveLength(0);

    // AC1 keyboard path: select the sensor node, Delete removes it for
    // real (bridge state, not just the canvas).
    await page.locator(".react-flow__node").nth(0).click();
    await expect(
      page.locator('[data-testid="logic-node-inspector-title"]'),
    ).toContainText("Animation Marker", { timeout: 15_000 });
    await page.keyboard.press("Delete");
    await expect(page.locator(".react-flow__node")).toHaveCount(1, {
      timeout: 15_000,
    });
    const beforeReload = await bridgeGraph(page);
    expect(beforeReload.nodes).toHaveLength(1);
    expect(beforeReload.nodes[0].node_type_id).toBe("actuator.set_animation");
    expect(beforeReload.edges).toHaveLength(0);
    await expect(page.locator('[data-testid="logic-graph-error"]')).toHaveCount(
      0,
    );
    log81("before-reload", {
      nodes: beforeReload.nodes.map((n: any) => n.node_type_id),
      edges: beforeReload.edges.length,
    });

    // AC1+AC2 across a real page reload: the persisted body (written by
    // dispatch) is restored by the blank-graph flow; the deleted sensor
    // and the disconnected edge stay gone.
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
    await page.evaluate(() => (window as any).__setEditorMode?.("logic"));
    await page
      .locator('[data-testid="recipe-picker"]')
      .waitFor({ state: "visible", timeout: 30_000 });
    await page.locator('[data-testid="recipe-blank-btn"]').click();
    await page
      .locator('[data-testid="logic-palette-item-sensor.animation_marker"]')
      .waitFor({ state: "visible", timeout: 30_000 });
    await expect(page.locator(".react-flow__node")).toHaveCount(1, {
      timeout: 15_000,
    });
    const afterReload = await bridgeGraph(page);
    expect(afterReload.nodes).toHaveLength(1);
    expect(afterReload.nodes[0].node_type_id).toBe("actuator.set_animation");
    expect(afterReload.edges).toHaveLength(0);
    log81("after-reload", {
      nodes: afterReload.nodes.map((n: any) => n.node_type_id),
      edges: afterReload.edges.length,
    });

    expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);
  });

  test("AC3: open failure from the recipe picker shows a visible error", async ({
    page,
  }) => {
    test.setTimeout(300_000);

    await bootToEditor(page);
    await page.evaluate(() => (window as any).__setEditorMode?.("logic"));
    await page
      .locator('[data-testid="recipe-picker"]')
      .waitFor({ state: "visible", timeout: 30_000 });

    // Inject the failure at the bridge seam the UI consumes (see header):
    // a listed entry always has a body, so no real open failure is
    // reachable from the picker. The UI catch/banner path is real.
    await page.evaluate(() => {
      (window as any).__editorTest__.open_logic_graph_asset = async () => {
        // Rust failures cross the bridge as thrown strings.
        throw "TASK81 simulated open failure";
      };
    });

    const recipeBtn = page.locator('[data-testid^="recipe-btn-"]').first();
    await expect(recipeBtn).toBeVisible({ timeout: 15_000 });
    await recipeBtn.click();

    await expect(
      page.locator('[data-testid="logic-graph-error"]'),
    ).toContainText("Could not open graph", { timeout: 15_000 });
    await expect(
      page.locator('[data-testid="logic-graph-error"]'),
    ).toContainText("TASK81 simulated open failure");
    // The picker stays up so the user can pick something else.
    await expect(page.locator('[data-testid="recipe-picker"]')).toBeVisible();
  });
});
