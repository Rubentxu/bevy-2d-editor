import { test, expect, type Page, type Locator } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task163-translate-trigger (TASK-163, spike TASK-159 F5 + connection) —
 * `actuator.translate` ("Set Position") is authorable in the logic
 * editor: palette add seeds scalar `x`/`y` field_values (0/0), the
 * inspector inputs persist through SetNodeField, an invalid number
 * shows a visible error and dispatches nothing, and a real handle
 * drag connects `sensor.key_pressed.pressed -> actuator.translate.
 * trigger`. The authored body persists across reload. Bridge state
 * (`get_logic_graph`) is asserted at every step.
 *
 * Firing effect honesty: the evaluator -> bus -> Play consumer half
 * (absolute assignment, idempotent) is proven at system level by the
 * Rust tests in `crates/editor-bevy/tests/task163_translate_trigger.rs`
 * (F2/F3, real `apply_actuator_outputs`); this spec proves the GUI
 * authoring surface that produces exactly that graph. The fresh
 * drag-only spec is TASK-165.
 *
 * Config: playwright.task163.config.ts (port 53163).
 */

const WASM_LOAD_TIMEOUT = 120_000;

function log163(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK163[${name}] ` + JSON.stringify(data));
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
  log163("drag", { fromNode, fromHandle, toNode, toHandle, src, dst });
  await page.mouse.move(src.x, src.y);
  await page.mouse.down();
  await page.mouse.move(dst.x, dst.y, { steps: 25 });
  await expect
    .poll(
      async () => (await page.locator(".react-flow__connection-path").count()) > 0,
      { timeout: 5_000 },
    )
    .toBe(true);
  await page.mouse.up();
}

test.describe("TASK-163 translate (Set Position) trigger + x/y fields", () => {
  test("author key sensor + Set Position with x/y, connect pressed->trigger, persist across reload", async ({
    page,
  }) => {
    test.setTimeout(600_000);

    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await bootToEditor(page);
    await enterBlankLogicGraph(page);

    // Add the key sensor by palette click; set its key to ArrowRight
    // through the inspector (the graph the Rust F2/F3 tests fire).
    await page
      .locator('[data-testid="logic-palette-item-sensor.key_pressed"]')
      .click();
    await expect(page.locator(".react-flow__node")).toHaveCount(1, {
      timeout: 15_000,
    });
    const keyInput = page.locator('[data-testid="logic-node-field-key"]');
    await expect(keyInput).toBeVisible({ timeout: 15_000 });
    await keyInput.fill("ArrowRight");
    await keyInput.blur();
    await expect
      .poll(
        async () =>
          (await bridgeGraph(page)).nodes.find(
            (n: any) => n.node_type_id === "sensor.key_pressed",
          )?.field_values?.key,
        { timeout: 15_000 },
      )
      .toBe("ArrowRight");

    // Add Set Position (actuator.translate) by palette click: the
    // inspector opens on it with seeded x/y = 0/0 (F5).
    await page
      .locator('[data-testid="logic-palette-item-actuator.translate"]')
      .click();
    await expect(page.locator(".react-flow__node")).toHaveCount(2, {
      timeout: 15_000,
    });
    await expect(
      page.locator('[data-testid="logic-node-inspector-title"]'),
    ).toContainText("Set Position", { timeout: 15_000 });
    const xInput = page.locator('[data-testid="logic-node-field-x"]');
    const yInput = page.locator('[data-testid="logic-node-field-y"]');
    await expect(xInput).toBeVisible({ timeout: 15_000 });
    await expect(yInput).toBeVisible({ timeout: 15_000 });
    await expect(xInput).toHaveValue("0");
    await expect(yInput).toHaveValue("0");
    await expect
      .poll(
        async () =>
          (await bridgeGraph(page)).nodes.find(
            (n: any) => n.node_type_id === "actuator.translate",
          )?.field_values,
        { timeout: 15_000 },
      )
      .toEqual({ x: 0, y: 0 });

    // Invalid number (emptied field — the reachable invalid state of
    // a type=number input): visible error, nothing dispatched.
    await xInput.click();
    await page.keyboard.press("Control+a");
    await page.keyboard.press("Backspace");
    await xInput.blur();
    await expect(
      page.locator('[data-testid="logic-graph-error"]'),
    ).toContainText('Field "Position X" must be a number.', {
      timeout: 15_000,
    });
    expect(
      (await bridgeGraph(page)).nodes.find(
        (n: any) => n.node_type_id === "actuator.translate",
      )?.field_values?.x,
      "invalid x was not dispatched (seeded 0 remains)",
    ).toBe(0);

    // Valid x/y save through SetNodeField on blur (F5).
    await xInput.fill("120");
    await xInput.blur();
    await expect
      .poll(
        async () =>
          (await bridgeGraph(page)).nodes.find(
            (n: any) => n.node_type_id === "actuator.translate",
          )?.field_values?.x,
        { timeout: 15_000 },
      )
      .toBe(120);
    await yInput.fill("-40");
    await yInput.blur();
    await expect
      .poll(
        async () =>
          (await bridgeGraph(page)).nodes.find(
            (n: any) => n.node_type_id === "actuator.translate",
          )?.field_values?.y,
        { timeout: 15_000 },
      )
      .toBe(-40);
    await expect(page.locator('[data-testid="logic-graph-error"]')).toHaveCount(
      0,
    );
    log163("xy-saved", { x: 120, y: -40 });

    const before = await bridgeGraph(page);
    const sensorId = before.nodes.find(
      (n: any) => n.node_type_id === "sensor.key_pressed",
    ).node_id;
    const actuatorId = before.nodes.find(
      (n: any) => n.node_type_id === "actuator.translate",
    ).node_id;
    await page.screenshot({ path: "/tmp/ux-fix-163/task163-authored.png" });

    // Real drag: sensor.pressed -> Set Position.trigger.
    await dragConnect(page, 0, "pressed", 1, "trigger");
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
    log163("connected", { edges: connected.edges });
    await page.screenshot({ path: "/tmp/ux-fix-163/task163-connected.png" });

    // Persist across a real reload (OPFS body restored by the
    // blank-graph flow): nodes, x/y and the edge all survive.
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
    const reloadedActuator = afterReload.nodes.find(
      (n: any) => n.node_type_id === "actuator.translate",
    );
    expect(reloadedActuator?.field_values).toEqual({ x: 120, y: -40 });
    expect(afterReload.edges).toEqual([
      expect.objectContaining({
        from_node: sensorId,
        from_port: "pressed",
        to_node: actuatorId,
        to_port: "trigger",
      }),
    ]);
    log163("after-reload", {
      nodes: afterReload.nodes.map((n: any) => n.node_type_id),
      edges: afterReload.edges,
    });

    expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);
  });
});
