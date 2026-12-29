import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { snapshot, dismissOnboardingIfVisible } from "./helpers/canonical-ui";

/**
 * TASK-780 — edit a logic graph full-screen from an actor and
 * locate its effect in game:
 *
 * AC1 Full-screen round trip: author a movement rule in a user
 *   graph (palette sensor.key_pressed wired to
 *   actuator.set_velocity, key set to ArrowRight in the node
 *   inspector), bind that graph to the actor from the Inspector,
 *   then open it from the actor ("Open Graph"): select the
 *   actuator, frame the canvas (wheel zoom), leave to Scene and
 *   return via the same button — the node, its selection and the
 *   exact viewport survive. Selecting a recorded activation tick
 *   then explains the sensor→actuator chain and highlights both.
 *   (Built-in recipes are immutable by design — the kernel rejects
 *   edits — so the rule is added to a user graph, as a user would.)
 * AC2 (Rust, not this spec): the same movement rule reproduced
 *   through logic.apply_command / logic.validate / logic.bind
 *   decides velocity_x=220 in Play and Player alike —
 *   `movement_rule_reproduced_via_commands_validates_binds_and_moves`
 *   (editor-bevy logic_recipes) and
 *   `movement_velocity_parity_across_both_delivery_adapters`
 *   (play-window). A visible node without that observable action
 *   does not count.
 * AC3 Degraded bridge / incompatible node: with descriptors gone,
 *   a node reports incompatibility for this destination and stays
 *   on the canvas; with get_logic_graph gone, the last valid graph
 *   stays visible but paused (palette disabled, cause named,
 *   single banner), failed graph reads do not repeat while the
 *   bridge is down, and the Reconnect button restores live reads.
 *
 * Config: playwright.task780.config.ts (own port 53780).
 */

const WASM_LOAD_TIMEOUT = 120_000;
const SCENE_NAME = "Task780 Main";
const USER_GRAPH = "default";
const SENSOR_TYPE = "sensor.key_pressed";
const ACTUATOR_TYPE = "actuator.set_velocity";

interface Attempt {
  step: string;
  ok: boolean;
  detail: string;
}
const attempts: Attempt[] = [];

function record(step: string, ok: boolean, detail = ""): void {
  attempts.push({ step, ok, detail });
  // eslint-disable-next-line no-console
  console.log(`TASK780[attempt] ${JSON.stringify({ step, ok, detail })}`);
}

async function attempt<T>(step: string, fn: () => Promise<T>): Promise<T> {
  try {
    const out = await fn();
    record(step, true);
    return out;
  } catch (e) {
    record(step, false, e instanceof Error ? e.message : String(e));
    throw e;
  }
}

function log780(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK780[${name}] ` + JSON.stringify(data));
}

interface ConsoleCounters {
  hookErrors: string[];
  pageErrors: string[];
}

function attachCounters(page: Page): ConsoleCounters {
  const counters: ConsoleCounters = { hookErrors: [], pageErrors: [] };
  page.on("pageerror", (e) => counters.pageErrors.push(String(e)));
  page.on("console", (msg) => {
    if (msg.type() !== "error") return;
    const text = msg.text();
    if (text.includes("useLogicGraph:")) counters.hookErrors.push(text);
  });
  return counters;
}

async function waitReady(page: Page): Promise<void> {
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.waitForFunction(
    () =>
      typeof (window as any).__editorTest__.get_scene_snapshot === "function" &&
      typeof (window as any).__editorTest__.get_logic_graph === "function" &&
      typeof (window as any).__editorTest__.get_node_descriptors ===
        "function" &&
      typeof (window as any).__editorTest__.getLogicReadHealth === "function" &&
      typeof (window as any).__setEditorMode === "function",
    undefined,
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await dismissOnboardingIfVisible(page);
}

async function boot(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await waitReady(page);
}

async function readHealth(page: Page) {
  return page.evaluate(() =>
    (window as any).__editorTest__.getLogicReadHealth(),
  );
}

async function readGraph(page: Page): Promise<any> {
  return page.evaluate(() => {
    const raw = (window as any).__editorTest__.get_logic_graph();
    return typeof raw === "string" ? JSON.parse(raw) : raw;
  });
}

async function nodeByType(page: Page, nodeTypeId: string): Promise<any> {
  const graph = await readGraph(page);
  return (graph.nodes as any[]).find((n) => n.node_type_id === nodeTypeId);
}

async function setMode(page: Page, mode: "scene" | "logic"): Promise<void> {
  await page.evaluate((m) => (window as any).__setEditorMode?.(m), mode);
}

async function submitPromptStep(
  page: Page,
  title: string,
  value: string,
): Promise<void> {
  await expect
    .poll(
      async () =>
        page.evaluate(
          () => document.activeElement?.getAttribute("data-testid") ?? null,
        ),
      { timeout: 30_000 },
    )
    .toBe("prompt-dialog-input");
  const input = page.locator('[data-testid="prompt-dialog-input"]');
  const confirm = page.locator('[data-testid="prompt-dialog-confirm-btn"]');
  await expect
    .poll(
      async () => {
        const currentTitle = await page
          .evaluate(
            () =>
              document.querySelector("#prompt-dialog-title")?.textContent ?? "",
          )
          .catch(() => "");
        if (currentTitle !== title) return true;
        await input.fill(value);
        if ((await input.inputValue().catch(() => "")) !== value) return false;
        await confirm.click({ timeout: 2_000 }).catch(() => undefined);
        return false;
      },
      { timeout: 120_000 },
    )
    .toBe(true);
}

async function componentValues(
  page: Page,
  entityId: string,
  typeId: string,
): Promise<Record<string, any> | undefined> {
  const snap = await snapshot(page);
  const ent = (snap.entities as any[]).find((e) => e.id === entityId);
  const comp = (ent?.components ?? []).find((c: any) => c.type_id === typeId);
  return comp?.values;
}

async function pickSchema(page: Page, entityId: string, typeId: string) {
  await page.locator(`[data-testid="add-component-btn-${entityId}"]`).click();
  await page.locator(`[data-testid="add-schema-${typeId}"]`).click();
}

async function setupSceneAndEntity(page: Page): Promise<string> {
  await page.locator('[data-testid="scene-tab-new-btn"]').click();
  await submitPromptStep(page, "New Scene", SCENE_NAME);
  await expect(
    page.locator(`[data-testid="scene-tab-${SCENE_NAME}"]`),
  ).toBeVisible({ timeout: 10_000 });
  await page.locator('[data-testid="add-entity-btn"]').click();
  await page.waitForFunction(
    () => {
      const doc = JSON.parse(
        (window as any).__editorTest__.get_scene_snapshot(),
      );
      return doc.entities.length === 1;
    },
    undefined,
    { timeout: 10_000 },
  );
  const entityId = (await snapshot(page)).entities[0].id;
  const row = page.locator(`[data-testid="hierarchy-entity-${entityId}"]`);
  await expect(row).toBeVisible({ timeout: 30_000 });
  await row.click({ timeout: 30_000 });
  log780("entity-created", { entityId });
  return entityId;
}

async function backToScene(page: Page): Promise<void> {
  const backBtn = page.locator('[data-testid="mode-context-bar-back-btn"]');
  if (await backBtn.isVisible().catch(() => false)) {
    await backBtn.click();
  } else {
    await setMode(page, "scene");
  }
  await expect(
    page.locator('[data-testid="mode-context-bar-mode"]'),
  ).toHaveText("Scene", { timeout: 15_000 });
}

async function selectEntity(page: Page, entityId: string): Promise<void> {
  await page.locator(`[data-testid="hierarchy-entity-${entityId}"]`).click({
    timeout: 30_000,
  });
}

async function openBoundGraph(page: Page): Promise<void> {
  const btn = page.locator('[data-testid="lb-open-graph-btn-direct"]');
  await expect(btn).toBeVisible({ timeout: 15_000 });
  await btn.focus();
  await page.keyboard.press("Enter");
  await expect(
    page.locator('[data-testid="mode-context-bar-mode"]'),
  ).toHaveText("Logic", { timeout: 15_000 });
  await expect(page.locator('[data-testid="recipe-picker"]')).toHaveCount(0, {
    timeout: 15_000,
  });
  await expect(
    page.locator(".react-flow__node", { hasText: SENSOR_TYPE }).first(),
  ).toBeVisible({ timeout: 15_000 });
}

interface Viewport {
  x: number;
  y: number;
  zoom: number;
}

async function readViewport(page: Page): Promise<Viewport | null> {
  const raw = await page.evaluate(() => {
    const el = document.querySelector(
      ".react-flow__viewport",
    ) as HTMLElement | null;
    return el?.style.transform ?? null;
  });
  if (!raw) return null;
  const m = /translate\(([-\d.]+)px,\s*([-\d.]+)px\)\s*scale\(([-\d.]+)\)/.exec(
    raw,
  );
  return m ? { x: Number(m[1]), y: Number(m[2]), zoom: Number(m[3]) } : null;
}

function viewportClose(a: Viewport | null, b: Viewport | null): boolean {
  if (!a || !b) return false;
  return (
    Math.abs(a.x - b.x) <= 1.5 &&
    Math.abs(a.y - b.y) <= 1.5 &&
    Math.abs(a.zoom - b.zoom) <= 0.02
  );
}

async function dragHandleToHandle(
  page: Page,
  fromTestId: string,
  fromHandleId: string,
  toTestId: string,
  toHandleId: string,
): Promise<void> {
  // TASK-67 pattern: address handles by data-handleid, scroll into
  // view, let React Flow settle its hover/valid state before drop.
  const source = page
    .locator(`[data-testid="${fromTestId}"]`)
    .locator(`[data-handleid="${fromHandleId}"]`);
  const target = page
    .locator(`[data-testid="${toTestId}"]`)
    .locator(`[data-handleid="${toHandleId}"]`);
  await source.waitFor({ state: "visible", timeout: 15_000 });
  await target.waitFor({ state: "visible", timeout: 15_000 });
  await source.scrollIntoViewIfNeeded();
  await page.waitForTimeout(300);
  const sBox = await source.boundingBox();
  const tBox = await target.boundingBox();
  expect(sBox, "source handle box").not.toBeNull();
  expect(tBox, "target handle box").not.toBeNull();
  await page.mouse.move(sBox!.x + sBox!.width / 2, sBox!.y + sBox!.height / 2);
  await page.mouse.down();
  await page.mouse.move(tBox!.x + tBox!.width / 2, tBox!.y + tBox!.height / 2, {
    steps: 25,
  });
  await page.waitForTimeout(500);
  await page.mouse.up();
}

test.describe("TASK-780 logic graph full-screen round trip and degraded bridge", () => {
  test("AC1 author movement rule, bind to actor, return preserving node/selection/framing, activation explains sensor->actuator; AC3 incompatible + degraded preserve + reconnect", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    const counters = attachCounters(page);
    page.on("dialog", async (dialog) => {
      await dialog.accept().catch(() => undefined);
    });

    // Wide viewport: the logic surface lays palette/canvas/inspector
    // side by side (narrow mode overlays the inspector on the canvas
    // and would cover the health banner's reconnect button).
    await page.setViewportSize({ width: 1600, height: 1000 });
    await boot(page);
    const entityId = await setupSceneAndEntity(page);

    // ── AC1: author the movement rule in a fresh user graph ──
    let sensorNodeId = "";
    let actuatorNodeId = "";
    await attempt("ac1-author-movement-rule-in-user-graph", async () => {
      await setMode(page, "logic");
      await page
        .locator('[data-testid="recipe-picker"]')
        .waitFor({ state: "visible", timeout: 30_000 });
      await page.locator('[data-testid="recipe-blank-btn"]').click();
      await expect(page.locator('[data-testid="recipe-picker"]')).toHaveCount(
        0,
        {
          timeout: 15_000,
        },
      );

      await page
        .locator(`[data-testid="logic-palette-item-${SENSOR_TYPE}"]`)
        .click({ timeout: 15_000 });
      await expect
        .poll(
          async () => (await nodeByType(page, SENSOR_TYPE))?.node_id ?? null,
          {
            timeout: 15_000,
            message: "sensor node persisted in user graph",
          },
        )
        .not.toBeNull();
      sensorNodeId = (await nodeByType(page, SENSOR_TYPE)).node_id;

      // Point the sensor at ArrowRight through its inspector field.
      const keyInput = page.locator('[data-testid="logic-node-field-key"]');
      await expect(keyInput).toBeVisible({ timeout: 10_000 });
      await keyInput.fill("ArrowRight");
      await page.keyboard.press("Tab");
      await expect
        .poll(
          async () =>
            (await nodeByType(page, SENSOR_TYPE))?.field_values?.key ?? null,
          { timeout: 15_000, message: "sensor key field persisted" },
        )
        .toBe("ArrowRight");

      await page
        .locator(`[data-testid="logic-palette-item-${ACTUATOR_TYPE}"]`)
        .click({ timeout: 15_000 });
      await expect
        .poll(
          async () => (await nodeByType(page, ACTUATOR_TYPE))?.node_id ?? null,
          { timeout: 15_000, message: "actuator node persisted in user graph" },
        )
        .not.toBeNull();
      actuatorNodeId = (await nodeByType(page, ACTUATOR_TYPE)).node_id;

      await dragHandleToHandle(
        page,
        `logic-node-${sensorNodeId}`,
        "pressed",
        `logic-node-${actuatorNodeId}`,
        "trigger",
      );
      await expect
        .poll(
          async () => {
            const g = await readGraph(page);
            return (g.edges as any[]).some(
              (e) =>
                e.from_node === sensorNodeId &&
                e.from_port === "pressed" &&
                e.to_node === actuatorNodeId &&
                e.to_port === "trigger",
            );
          },
          { timeout: 15_000, message: "movement edge persisted in graph" },
        )
        .toBe(true);
      log780("movement-rule-authored", { sensorNodeId, actuatorNodeId });
    });

    // ── AC1: bind the user graph to the actor, open it from there ──
    await attempt("ac1-bind-user-graph-and-open-from-actor", async () => {
      await backToScene(page);
      await selectEntity(page, entityId);
      if (
        (await componentValues(page, entityId, "editor.Sprite2D")) === undefined
      ) {
        await pickSchema(page, entityId, "editor.Sprite2D");
        await expect
          .poll(
            async () => componentValues(page, entityId, "editor.Sprite2D"),
            {
              timeout: 15_000,
              message: "Sprite2D materialized for binding",
            },
          )
          .toBeDefined();
      }
      await page.locator('[data-testid="lb-add-btn"]').click();
      await page
        .locator('[data-testid="recipe-picker"]')
        .waitFor({ state: "visible", timeout: 30_000 });
      await page.locator(`[data-testid="recipe-btn-${USER_GRAPH}"]`).click({
        timeout: 30_000,
      });
      await expect(page.locator('[data-testid="lb-entry-direct"]')).toBeVisible(
        {
          timeout: 15_000,
        },
      );
      await expect
        .poll(
          async () => componentValues(page, entityId, "editor.LogicBinding"),
          { timeout: 15_000, message: "user graph bound in scene document" },
        )
        .toMatchObject({ asset_id: USER_GRAPH });

      log780("graph-before-open-from-actor", {
        nodes: ((await readGraph(page))?.nodes as any[] | undefined)?.length,
      });
      await openBoundGraph(page).catch(async (e) => {
        log780("open-from-actor-failed-state", {
          error: e instanceof Error ? e.message : String(e),
          graph: await readGraph(page).catch(() => null),
          health: await readHealth(page).catch(() => null),
        });
        throw e;
      });
      await expect(
        page.locator(`[data-testid="logic-node-${actuatorNodeId}"]`),
      ).toBeVisible({ timeout: 15_000 });
      log780("bound-and-opened-from-actor", { entityId });
    });

    // ── AC1: select actuator, frame canvas, leave, return — node,
    //    selection and viewport survive the round trip ──
    await attempt("ac1-return-preserves-node-selection-framing", async () => {
      await page
        .locator(`[data-testid="logic-node-${actuatorNodeId}"]`)
        .click({ timeout: 15_000 });
      await expect(
        page.locator('[data-testid="logic-node-inspector"]'),
      ).toContainText(actuatorNodeId, { timeout: 10_000 });
      const before = await readViewport(page);
      expect(before, "initial viewport readable").not.toBeNull();
      const box = await page.locator(".react-flow").first().boundingBox();
      expect(box, "canvas wrapper box").not.toBeNull();
      await page.mouse.move(box!.x + box!.width / 2, box!.y + box!.height / 2);
      await page.mouse.wheel(0, -900);
      await page.waitForTimeout(600);
      const framed = await readViewport(page);
      expect(
        framed && before && Math.abs(framed.zoom - before.zoom) > 0.05,
        `wheel zoom changed framing (${JSON.stringify(before)} -> ${JSON.stringify(framed)})`,
      ).toBe(true);

      await backToScene(page);
      await selectEntity(page, entityId);
      await openBoundGraph(page);

      await expect(
        page.locator(`[data-testid="logic-node-${actuatorNodeId}"]`),
      ).toBeVisible({ timeout: 15_000 });
      await expect(
        page.locator('[data-testid="logic-node-inspector"]'),
      ).toContainText(actuatorNodeId, { timeout: 10_000 });
      const restored = await readViewport(page);
      expect(
        viewportClose(restored, framed),
        `viewport restored (${JSON.stringify(framed)} -> ${JSON.stringify(restored)})`,
      ).toBe(true);
      log780("round-trip-preserved", { actuatorNodeId, framed, restored });
    });

    // ── AC1: a recorded activation explains sensor -> actuator ──
    await attempt("ac1-activation-explains-sensor-actuator", async () => {
      await backToScene(page);
      await selectEntity(page, entityId);
      await page.locator('[data-testid="play-btn"]').click();
      await expect(page.locator('[data-testid="stop-btn"]')).toBeVisible({
        timeout: 30_000,
      });
      await page.waitForTimeout(1_500);
      // Focus the game canvas so Bevy's keyboard state sees the hold
      // (the TASK-452 jump journey holds keys the same way in Play).
      await page
        .locator("canvas")
        .first()
        .click({ timeout: 10_000 })
        .catch(() => undefined);
      await page.keyboard.down("ArrowRight");
      await page.waitForTimeout(2_500);
      await page.keyboard.up("ArrowRight");
      log780("activation-probe", {
        events: await page
          .evaluate(() => {
            const t = (window as any).__editorTest__;
            const fn = t?.get_logic_activation_events_wasm;
            if (typeof fn !== "function") return "no-fn";
            try {
              const raw = fn();
              return typeof raw === "string" ? raw.slice(0, 400) : raw;
            } catch (e) {
              return String(e);
            }
          })
          .catch(() => "eval-failed"),
      });
      await page.locator('[data-testid="stop-btn"]').click();
      await expect(page.locator('[data-testid="play-btn"]')).toBeVisible({
        timeout: 30_000,
      });
      await selectEntity(page, entityId);
      await openBoundGraph(page);

      const tickHandle = await page.waitForFunction(
        (prefix: string) => {
          const sel = document.querySelector(
            '[data-testid="logic-activation-tick-select"]',
          ) as HTMLSelectElement | null;
          const opt = Array.from(sel?.options ?? []).find((o) =>
            o.value.startsWith(prefix),
          );
          return opt?.value ?? null;
        },
        `${sensorNodeId}@`,
        { timeout: 30_000, polling: 500 },
      );
      const tickValue = (await tickHandle.jsonValue()) as string;
      expect(tickValue, "recorded sensor activation").toBeTruthy();
      await page
        .locator('[data-testid="logic-activation-tick-select"]')
        .selectOption(tickValue);

      const panel = page.locator('[data-testid="logic-explanation"]');
      await expect(panel).toBeVisible({ timeout: 15_000 });
      await expect(panel).toContainText(sensorNodeId);
      await expect(panel).toContainText(actuatorNodeId);
      await expect(
        page.locator(`[data-testid="logic-node-${sensorNodeId}"]`),
      ).toHaveAttribute("data-explained", "true", { timeout: 15_000 });
      await expect(
        page.locator(`[data-testid="logic-node-${actuatorNodeId}"]`),
      ).toHaveAttribute("data-explained", "true", { timeout: 15_000 });
      log780("activation-explained", { tickValue });
    });

    // ── AC3: incompatible node (descriptors gone) stays + reports ──
    await attempt("ac3-incompatible-node-reported-and-kept", async () => {
      await page.evaluate(() => {
        const t = (window as any).__editorTest__;
        (t as any).__t780OrigDescriptors = t.get_node_descriptors;
        t.get_node_descriptors = undefined;
      });
      await backToScene(page);
      await selectEntity(page, entityId);
      await openBoundGraph(page);
      await expect
        .poll(async () => (await readHealth(page)).descriptors, {
          timeout: 20_000,
          message: "descriptor read reports unavailable",
        })
        .toMatchObject({ status: "unavailable" });
      await page
        .locator(`[data-testid="logic-node-${sensorNodeId}"]`)
        .click({ timeout: 15_000 });
      await expect(
        page.locator(`[data-testid="logic-node-${sensorNodeId}"]`),
      ).toHaveAttribute("data-incompatible", "true", { timeout: 15_000 });
      await expect(
        page.locator('[data-testid="logic-node-inspector-incompatible"]'),
      ).toBeVisible({ timeout: 15_000 });
      await expect(
        page.locator('[data-testid="logic-node-inspector-incompatible"]'),
      ).toContainText(SENSOR_TYPE);

      await page.evaluate(() => {
        const t = (window as any).__editorTest__;
        t.get_node_descriptors = (t as any).__t780OrigDescriptors;
      });
      await page
        .locator('[data-testid="logic-read-health-retry"]')
        .click({ timeout: 15_000 });
      await expect
        .poll(async () => (await readHealth(page)).descriptors, {
          timeout: 20_000,
          message: "descriptor read available after reconnect",
        })
        .toMatchObject({ status: "available" });
      await expect(
        page.locator('[data-testid="logic-node-inspector-incompatible"]'),
      ).toHaveCount(0, { timeout: 15_000 });
      log780("incompatible-recovered", {});
    });

    // ── AC3: degraded graph bridge preserves the last valid graph,
    //    pauses editing, does not repeat failed reads, reconnects ──
    await attempt(
      "ac3-degraded-preserves-last-valid-and-reconnects",
      async () => {
        await backToScene(page);
        await selectEntity(page, entityId);
        await page.evaluate(() => {
          const t = (window as any).__editorTest__;
          (t as any).__t780OrigGraph = t.get_logic_graph;
          (window as any).__t780GraphReads = 0;
          t.get_logic_graph = () => {
            (window as any).__t780GraphReads += 1;
            throw new Error("get_logic_graph export not available");
          };
        });
        await openBoundGraph(page);
        await expect
          .poll(async () => (await readHealth(page)).graph, {
            timeout: 20_000,
            message: "graph read reports unavailable",
          })
          .toMatchObject({ status: "unavailable" });
        await expect(
          page.locator('[data-testid="logic-read-health"]'),
        ).toBeVisible({ timeout: 15_000 });
        await expect(
          page.locator('[data-testid="logic-read-health"]'),
        ).toContainText("get_logic_graph export not available");
        await expect(
          page.locator('[data-testid="logic-read-health"]'),
        ).toHaveCount(1);
        await expect(
          page.locator('[data-testid="logic-read-health-preserved"]'),
        ).toBeVisible({ timeout: 15_000 });
        await expect(
          page.locator('[data-testid="logic-read-health-preserved"]'),
        ).toContainText(USER_GRAPH);
        await expect(
          page.locator(`[data-testid="logic-node-${sensorNodeId}"]`),
        ).toBeVisible({ timeout: 15_000 });
        await expect(
          page.locator(`[data-testid="logic-palette-item-${ACTUATOR_TYPE}"]`),
        ).toBeDisabled({ timeout: 15_000 });

        const settled = await page.evaluate(
          () => (window as any).__t780GraphReads as number,
        );
        await page.waitForTimeout(3_500);
        const later = await page.evaluate(
          () => (window as any).__t780GraphReads as number,
        );
        expect(
          later,
          `failed graph reads must not repeat while degraded (${settled} -> ${later})`,
        ).toBe(settled);
        expect(counters.hookErrors).toEqual([]);
        record(
          "ac3-degraded-no-repeat-probes",
          true,
          `counter stable at ${settled} over 3.5s`,
        );

        await page.evaluate(() => {
          const t = (window as any).__editorTest__;
          t.get_logic_graph = (t as any).__t780OrigGraph;
        });
        await page
          .locator('[data-testid="logic-read-health-retry"]')
          .click({ timeout: 15_000 });
        await expect
          .poll(async () => (await readHealth(page)).graph, {
            timeout: 20_000,
            message: "graph read available after reconnect",
          })
          .toMatchObject({ status: "available" });
        await expect(
          page.locator('[data-testid="logic-read-health-preserved"]'),
        ).toHaveCount(0, { timeout: 15_000 });
        await expect(
          page.locator(`[data-testid="logic-palette-item-${ACTUATOR_TYPE}"]`),
        ).toBeEnabled({ timeout: 15_000 });
        await expect(
          page.locator(`[data-testid="logic-node-${actuatorNodeId}"]`),
        ).toBeVisible({ timeout: 15_000 });
        log780("degraded-reconnected", { settled, later });
      },
    );

    const failed = attempts.filter((a) => !a.ok);
    log780("attempts-summary", {
      total: attempts.length,
      failed,
      hookErrors: counters.hookErrors.length,
      pageErrors: counters.pageErrors.length,
    });
    expect(failed, `failed attempts: ${JSON.stringify(failed)}`).toEqual([]);
    expect(counters.hookErrors).toEqual([]);
    expect(counters.pageErrors).toEqual([]);
  });
});
