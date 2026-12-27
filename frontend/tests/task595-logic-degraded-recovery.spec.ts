import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import {
  snapshot,
  dismissOnboardingIfVisible,
  saveSceneViaUi,
} from "./helpers/canonical-ui";

/**
 * TASK-595 (BR-05 R22) — recover the logic editor from a degraded
 * bridge (missing `get_logic_graph` export) and show the effect:
 *
 * AC1 Degraded: destroying the `get_logic_graph` binding in the live
 *   registry (TASK-329 `__editorTest__` seam, TASK-483 pattern) makes
 *   the shared logic-read health report unavailable with the naming
 *   cause; the logic editor AND the inspector show it exactly once;
 *   no hook/bridge console error repeats while the absence stands
 *   (no error polling loop). Scene editing stays operational.
 * AC2 Recovery + full mutation: restoring the binding and pressing
 *   the Inspector's "Open Graph" button (by keyboard) opens the
 *   entity's bound graph on the canvas (no recipe picker). Then
 *   adding a scene component is proven end to end: card visible,
 *   field row visible/editable, typed value committed by Enter and
 *   re-read from the persisted scene document.
 * AC3 Reload + keyboard: after saving via GUI and reloading the
 *   page, the persisted component value reads back, and the bound
 *   graph opens again from the keyboard-focused button. Every
 *   attempt (including failed ones) is registered in the
 *   TASK595[attempt] log lines and asserted at the end.
 *
 * Config: playwright.task595.config.ts (own port 53595).
 */

const WASM_LOAD_TIMEOUT = 120_000;
const SCENE_NAME = "Task595 Main";
const BOUND_GRAPH = "lga_recipe_jump";
const BOUND_NODE = "sensor.key_pressed";
const NAME_VALUE = "Task595Hero";

interface Attempt {
  step: string;
  ok: boolean;
  detail: string;
}
const attempts: Attempt[] = [];

function record(step: string, ok: boolean, detail = ""): void {
  attempts.push({ step, ok, detail });
  // eslint-disable-next-line no-console
  console.log(`TASK595[attempt] ${JSON.stringify({ step, ok, detail })}`);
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

function log595(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK595[${name}] ` + JSON.stringify(data));
}

interface ConsoleCounters {
  hookErrors: string[];
  bridgeReadErrors: string[];
  pageErrors: string[];
}

function attachCounters(page: Page): ConsoleCounters {
  const counters: ConsoleCounters = {
    hookErrors: [],
    bridgeReadErrors: [],
    pageErrors: [],
  };
  page.on("pageerror", (e) => counters.pageErrors.push(String(e)));
  page.on("console", (msg) => {
    if (msg.type() !== "error") return;
    const text = msg.text();
    if (text.includes("useLogicGraph:")) counters.hookErrors.push(text);
    if (text.includes("[bridge] Logic read")) {
      counters.bridgeReadErrors.push(text);
    }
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

async function setMode(page: Page, mode: "scene" | "logic"): Promise<void> {
  await page.evaluate((m) => (window as any).__setEditorMode?.(m), mode);
}

/** Destroy only `get_logic_graph` in the live registry (TASK-483 seam). */
async function destroyGraphBinding(page: Page): Promise<void> {
  await page.evaluate(() => {
    const t = (window as any).__editorTest__;
    (t as any).__task595OrigGraph = t.get_logic_graph;
    t.get_logic_graph = undefined;
  });
}

async function restoreGraphBinding(page: Page): Promise<void> {
  await page.evaluate(() => {
    const t = (window as any).__editorTest__;
    t.get_logic_graph = (t as any).__task595OrigGraph;
  });
}

/** Fill the open prompt dialog and confirm (TASK-483 pattern). */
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

/** Document component values for one entity/type (read-only probe). */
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

/** Named scene + one GUI-created entity, selected in the hierarchy. */
async function setupSceneAndEntity(page: Page): Promise<string> {
  await page.locator('[data-testid="scene-tab-new-btn"]').click();
  await submitPromptStep(page, "New Scene", SCENE_NAME);
  await expect(
    page.locator(`[data-testid="scene-tab-${SCENE_NAME}"]`),
  ).toBeVisible({ timeout: 10_000 });

  await page.locator('[data-testid="add-entity-btn"]').click();
  await page.waitForFunction(
    () => {
      // eslint-disable-next-line @typescript-eslint/no-explicit-any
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
  log595("entity-created", { entityId });
  return entityId;
}

/** Bind the built-in jump recipe to the entity through the Inspector GUI. */
async function bindBuiltinGraph(page: Page, entityId: string): Promise<void> {
  await attempt("bind-builtin-graph-gui", async () => {
    // Direct binding needs Sprite2D; add it only when the creation
    // template did not already carry one.
    if (
      (await componentValues(page, entityId, "editor.Sprite2D")) === undefined
    ) {
      await pickSchema(page, entityId, "editor.Sprite2D");
      await expect
        .poll(async () => componentValues(page, entityId, "editor.Sprite2D"), {
          timeout: 15_000,
          message: "Sprite2D materialized for binding",
        })
        .toBeDefined();
    }
    await page.locator('[data-testid="lb-add-btn"]').click();
    await page
      .locator('[data-testid="recipe-picker"]')
      .waitFor({ state: "visible", timeout: 30_000 });
    await page
      .locator(`[data-testid="recipe-btn-${BOUND_GRAPH}"]`)
      .click({ timeout: 30_000 });
    await expect(page.locator('[data-testid="lb-entry-direct"]')).toBeVisible({
      timeout: 15_000,
    });
    await expect
      .poll(
        async () => componentValues(page, entityId, "editor.LogicBinding"),
        {
          timeout: 15_000,
          message: "binding persisted in scene document",
        },
      )
      .toMatchObject({ asset_id: BOUND_GRAPH });
  });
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

/** Open the bound graph via the Inspector button activated by keyboard. */
async function openBoundGraphByKeyboard(page: Page): Promise<void> {
  const btn = page.locator('[data-testid="lb-open-graph-btn-direct"]');
  await expect(btn).toBeVisible({ timeout: 15_000 });
  await btn.focus();
  await page.keyboard.press("Enter");
}

async function expectBoundGraphOnCanvas(page: Page): Promise<void> {
  await expect(
    page.locator('[data-testid="mode-context-bar-mode"]'),
  ).toHaveText("Logic", { timeout: 15_000 });
  const editor = page.locator('[data-testid="logic-graph-editor"]');
  await expect(editor).toBeVisible({ timeout: 15_000 });
  await expect(editor).not.toHaveAttribute("data-logic-state", "recipe-picker");
  await expect(page.locator('[data-testid="recipe-picker"]')).toHaveCount(0);
  await expect(
    page.locator(".react-flow__node", { hasText: BOUND_NODE }).first(),
  ).toBeVisible({ timeout: 15_000 });
}

test.describe("TASK-595 logic editor degraded-bridge recovery", () => {
  test("absence shows cause once without loop; recovery button opens bound graph; add-component mutation persists across reload by keyboard", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    const counters = attachCounters(page);
    const dialogs: string[] = [];
    page.on("dialog", async (dialog) => {
      dialogs.push(dialog.type());
      await dialog.accept().catch(() => undefined);
    });

    await boot(page);
    const entityId = await setupSceneAndEntity(page);
    await bindBuiltinGraph(page, entityId);

    // ── AC1: degrade by destroying only get_logic_graph ──
    await attempt("degrade-get-logic-graph", async () => {
      await destroyGraphBinding(page);
      await setMode(page, "logic");
      await expect
        .poll(async () => (await readHealth(page)).graph, {
          timeout: 20_000,
          message: "graph read reports unavailable",
        })
        .toEqual({
          status: "unavailable",
          cause: "get_logic_graph export not available",
        });
      const banner = page.locator('[data-testid="logic-read-health"]');
      await expect(banner).toBeVisible({ timeout: 15_000 });
      await expect(banner).toContainText(
        "get_logic_graph export not available",
      );
      await expect(banner).toHaveCount(1);
      // The other reads are untouched by this single-export absence.
      const health = await readHealth(page);
      expect(health.logState.status).toBe("available");
      expect(health.descriptors.status).toBe("available");
      log595("degraded-health", { health });
    });

    // No error loop: let every mounted instance settle/re-read, then
    // count. Unavailable is carried by health, never by hook errors.
    await page.waitForTimeout(3_000);
    expect(
      counters.hookErrors,
      `hook errors while degraded: ${counters.hookErrors.join(" | ")}`,
    ).toEqual([]);
    expect(
      counters.bridgeReadErrors,
      `bridge read errors while degraded: ${counters.bridgeReadErrors.join(" | ")}`,
    ).toEqual([]);
    record(
      "degraded-no-error-loop",
      true,
      "3s settled, zero hook/bridge errors",
    );

    // Inspector shows the same single cause in scene mode.
    await attempt("degraded-inspector-cause", async () => {
      await backToScene(page);
      await selectEntity(page, entityId);
      const notice = page.locator('[data-testid="logic-binding-read-health"]');
      await expect(notice).toBeVisible({ timeout: 15_000 });
      await expect(notice).toContainText(
        "get_logic_graph export not available",
      );
    });

    // Degraded open attempt: the button exists and the failure stays
    // visible (picker + aggregated cause), without an error loop.
    await attempt("degraded-open-graph-button", async () => {
      await page
        .locator('[data-testid="lb-open-graph-btn-direct"]')
        .click({ timeout: 10_000 });
      await expect(
        page.locator('[data-testid="mode-context-bar-mode"]'),
      ).toHaveText("Logic", { timeout: 15_000 });
      await expect(
        page.locator('[data-testid="logic-read-health"]'),
      ).toContainText("get_logic_graph export not available", {
        timeout: 15_000,
      });
      await expect(
        page.locator(".react-flow__node", { hasText: BOUND_NODE }),
      ).toHaveCount(0);
    });
    await page.waitForTimeout(2_000);
    expect(counters.hookErrors).toEqual([]);
    record(
      "degraded-open-no-loop",
      true,
      "zero hook errors after degraded open",
    );

    // ── AC2: restore the bridge; the button opens the bound graph ──
    await attempt("recover-open-bound-graph-keyboard", async () => {
      await restoreGraphBinding(page);
      await backToScene(page);
      await selectEntity(page, entityId);
      await openBoundGraphByKeyboard(page);
      await expectBoundGraphOnCanvas(page);
    });
    log595("recovered-bound-graph", {
      health: await readHealth(page),
    });

    // ── AC2 (mutation): add component = card + field + persisted read ──
    await attempt("add-component-full-mutation", async () => {
      await backToScene(page);
      await selectEntity(page, entityId);
      if (
        (await componentValues(page, entityId, "editor.Name")) === undefined
      ) {
        await pickSchema(page, entityId, "editor.Name");
      }
      const card = page.locator('[data-testid="component-editor.Name"]');
      await expect(card).toBeVisible({ timeout: 15_000 });
      await expect(card.locator('[data-testid="field-row-name"]')).toBeVisible({
        timeout: 10_000,
      });
      await expect
        .poll(async () => componentValues(page, entityId, "editor.Name"), {
          timeout: 15_000,
          message: "editor.Name materialized in scene document",
        })
        .toHaveProperty("name");
      // Edit the field by keyboard (Enter commits, TASK-154 contract).
      const input = page
        .locator('[data-testid="field-row-name"] input')
        .first();
      await input.click();
      await page.keyboard.press("Control+a");
      await page.keyboard.type(NAME_VALUE);
      await page.keyboard.press("Enter");
      await expect
        .poll(async () => componentValues(page, entityId, "editor.Name"), {
          timeout: 15_000,
          message: "edited name persisted in scene document",
        })
        .toMatchObject({ name: NAME_VALUE });
      log595("mutation-persisted", {
        values: await componentValues(page, entityId, "editor.Name"),
      });
    });

    // ── AC3: save via GUI, reload, keyboard-repeat ──
    await attempt("save-and-reload-keyboard-repeat", async () => {
      await saveSceneViaUi(page, SCENE_NAME);
      await expect
        .poll(
          async () =>
            page
              .locator('[data-testid="status-bar-dirty"]')
              .getAttribute("data-state")
              .catch(() => null),
          { timeout: 20_000, message: "scene saved clean before reload" },
        )
        .toBe("saved");
      await page.reload();
      await waitReady(page);
      if (
        (await componentValues(page, entityId, "editor.Name")) === undefined
      ) {
        const tab = page.locator(`[data-testid="scene-tab-${SCENE_NAME}"]`);
        await expect(tab).toBeVisible({ timeout: 15_000 });
        await tab.click();
      }
      await expect
        .poll(async () => componentValues(page, entityId, "editor.Name"), {
          timeout: 20_000,
          message: "persisted editor.Name re-read after reload",
        })
        .toMatchObject({ name: NAME_VALUE });
      await selectEntity(page, entityId);
      await expect(
        page.locator('[data-testid="field-row-name"] input').first(),
      ).toHaveValue(NAME_VALUE, { timeout: 15_000 });
      await openBoundGraphByKeyboard(page);
      await expectBoundGraphOnCanvas(page);
      log595("after-reload", {
        values: await componentValues(page, entityId, "editor.Name"),
        health: await readHealth(page),
      });
    });

    // Every registered attempt must have succeeded by the end; failed
    // attempts remain visible in the log above, never silently dropped.
    const failed = attempts.filter((a) => !a.ok);
    log595("attempts-summary", {
      total: attempts.length,
      failed,
      dialogs,
      hookErrors: counters.hookErrors.length,
      bridgeReadErrors: counters.bridgeReadErrors.length,
    });
    expect(failed, `failed attempts: ${JSON.stringify(failed)}`).toEqual([]);
    expect(counters.hookErrors).toEqual([]);
    expect(counters.bridgeReadErrors).toEqual([]);
    expect(counters.pageErrors).toEqual([]);
  });
});
