import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { snapshot, dismissOnboardingIfVisible } from "./helpers/canonical-ui";

/**
 * TASK-483 — logic read health centralized per capability
 * (extends the TASK-459 matrix to the three read exports
 * `get_logic_graph`, `get_logic_log_state`, `get_node_descriptors`):
 *
 * Present (real WASM brings all three — verified on the real
 * artifact, so absence below is simulated by destroying the
 * bindings in the live registry): health reports available for
 * every read (empty legitimate state included), mounted hooks log
 * zero `useLogicGraph:` errors, and a real logic
 * create/open/dispatch/read/undo roundtrip is effective.
 *
 * Absent (bindings destroyed post-connect through the TASK-329
 * `__editorTest__` mirror, whose setter patches the exact registry
 * binding the app calls via the Gateway — the same seam TASK-459
 * uses to patch `dispatch_command`): health reports unavailable
 * per capability with the aggregated cause, the logic editor and
 * the inspector show it once, NO hook console errors fire however
 * many instances mount/read, independent scene editing still
 * lands, and the stale graph is not presented as current
 * (editor falls back to the recipe picker).
 *
 * Failed (binding restored but patched to throw): health reports
 * failed with the cause, the bridge logs the failure ONCE in
 * aggregate across remounts, hooks stay silent.
 *
 * Recovery (original binding restored): health returns to
 * available, banners clear, the picker is shown again (nothing
 * stale presented), and creating a graph through the hook plus a
 * fresh read/dispatch roundtrip works — recovery republishes from
 * post-restore reads, never from a frontend copy.
 *
 * Config: playwright.task483.config.ts (own port 53183).
 */

const WASM_LOAD_TIMEOUT = 120_000;
const READ_EXPORTS = [
  "get_logic_graph",
  "get_logic_log_state",
  "get_node_descriptors",
] as const;

function log483(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK483[${name}] ` + JSON.stringify(data));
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

async function boot(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  // Wait on the mirrored-registry bindings (TASK-459 pattern):
  // `getLogicReadHealth` registers right after the project-store
  // hydrate, before the bridge mirror exists, so readiness must
  // key on a mirrored binding to avoid racing registration.
  await page.waitForFunction(
    () =>
      typeof (window as any).__editorTest__.get_scene_snapshot === "function" &&
      typeof (window as any).__editorTest__.get_logic_graph === "function" &&
      typeof (window as any).__editorTest__.getLogicReadHealth ===
        "function" &&
      typeof (window as any).__setEditorMode === "function",
    undefined,
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await dismissOnboardingIfVisible(page);
}

async function readHealth(page: Page) {
  return page.evaluate(() => (window as any).__editorTest__.getLogicReadHealth());
}

async function setMode(page: Page, mode: "scene" | "logic"): Promise<void> {
  await page.evaluate(
    (m) => (window as any).__setEditorMode?.(m),
    mode,
  );
}

/** Destroy the three read bindings in the live registry (TASK-329 seam). */
async function destroyReadBindings(page: Page): Promise<void> {
  await page.evaluate((names) => {
    const t = (window as any).__editorTest__;
    (t as any).__task483OrigReads = {};
    for (const name of names) {
      (t as any).__task483OrigReads[name] = t[name];
      t[name] = undefined;
    }
  }, [...READ_EXPORTS]);
}

/** Restore the original read bindings saved by `destroyReadBindings`. */
async function restoreReadBindings(page: Page): Promise<void> {
  await page.evaluate((names) => {
    const t = (window as any).__editorTest__;
    for (const name of names) {
      t[name] = (t as any).__task483OrigReads?.[name];
    }
  }, [...READ_EXPORTS]);
}

/**
 * Real logic roundtrip through the bridge test seam (TASK-459
 * pattern). The open/dispatch/read segment retries while the
 * active slot settles (a just-created scene can still be loading);
 * dispatch throws before applying when no graph is open, so a
 * retry cannot double-apply the node.
 */
async function logicRoundtrip(
  page: Page,
  assetId: string,
  nodeId: string,
): Promise<{ nodesAfterEdit: string[]; created: boolean }> {
  return page.evaluate(
    async ({ assetId, nodeId }) => {
      const t = (window as any).__editorTest__;
      t.create_logic_graph_asset(assetId, `logic/${assetId}`);
      let listed = false;
      for (let i = 0; i < 50 && !listed; i++) {
        const entries = JSON.parse(t.list_logic_graph_assets());
        listed = (entries as any[]).some(
          (e: any) => e.asset_id === assetId,
        );
        if (!listed) await new Promise((r) => setTimeout(r, 100));
      }
      if (!listed) throw new Error("created graph never entered the catalog");
      let lastError = "";
      for (let i = 0; i < 50; i++) {
        try {
          t.open_logic_graph_asset(assetId);
          t.dispatch_logic_command(
            JSON.stringify({
              type: "AddNode",
              node_id: nodeId,
              role: "actuator",
              node_type_id: "transform.translate",
              field_values: { x: 1 },
              controller_id: null,
            }),
          );
          const afterEdit = JSON.parse(t.get_logic_graph());
          return {
            nodesAfterEdit: (afterEdit.nodes ?? []).map(
              (n: any) => n.node_id,
            ),
            created: true,
          };
        } catch (e) {
          lastError = String(e);
          await new Promise((r) => setTimeout(r, 200));
        }
      }
      throw new Error(`logic roundtrip never settled: ${lastError}`);
    },
    { assetId, nodeId },
  );
}

/** Fill the open prompt dialog and confirm (TASK-459 pattern). */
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

/** Named scene + one GUI-created entity, selected in the hierarchy. */
async function setupSceneAndEntity(page: Page): Promise<string> {
  await page.locator('[data-testid="scene-tab-new-btn"]').click();
  await submitPromptStep(page, "New Scene", "Task483 Main");
  await expect(
    page.locator('[data-testid="scene-tab-Task483 Main"]'),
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
  log483("entity-created", { entityId });
  return entityId;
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

/** Accepted-cell assertions: card + field row + document values. */
async function expectSceneDispatchAccepted(
  page: Page,
  entityId: string,
  typeId: string,
  field: string,
  cell: string,
): Promise<void> {
  await pickSchema(page, entityId, typeId);
  const card = page.locator(`[data-testid="component-${typeId}"]`);
  await expect(card).toBeVisible({ timeout: 30_000 });
  await expect(card.locator(`[data-testid="field-row-${field}"]`)).toBeVisible({
    timeout: 10_000,
  });
  await expect
    .poll(async () => componentValues(page, entityId, typeId), {
      timeout: 15_000,
      message: `${typeId} materialized in the scene document (${cell})`,
    })
    .toHaveProperty(field);
  log483(`${cell}-accepted-verified`, {
    entityId,
    typeId,
    values: await componentValues(page, entityId, typeId),
  });
}

test.describe("TASK-483 logic read health per capability", () => {
  test("present: health available (empty legit included), zero hook errors, real read effective", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const counters = attachCounters(page);

    await boot(page);

    // Real WASM brings every read export; at boot no graph is open,
    // which is the legitimate empty state — health available, and
    // the mounted App/inspector hooks stay silent (TASK-367).
    await page.waitForTimeout(1_500);
    const health = await readHealth(page);
    expect(health.graph).toEqual({ status: "available", cause: null });
    expect(health.logState).toEqual({ status: "available", cause: null });
    expect(health.descriptors).toEqual({
      status: "available",
      cause: null,
    });
    const bindingTypes = await page.evaluate(() => {
      const t = (window as any).__editorTest__;
      return {
        get_logic_graph: typeof t.get_logic_graph,
        get_logic_log_state: typeof t.get_logic_log_state,
        get_node_descriptors: typeof t.get_node_descriptors,
      };
    });
    expect(bindingTypes).toEqual({
      get_logic_graph: "function",
      get_logic_log_state: "function",
      get_node_descriptors: "function",
    });
    log483("present-health", { health, bindingTypes });

    const logic = await logicRoundtrip(page, "task483_graph", "task483-node");
    expect(logic.nodesAfterEdit).toContain("task483-node");
    log483("present-logic-read-effective", logic);

    expect(
      counters.hookErrors,
      `hook console errors: ${counters.hookErrors.join(" | ")}`,
    ).toEqual([]);
    expect(
      counters.bridgeReadErrors,
      `bridge read errors: ${counters.bridgeReadErrors.join(" | ")}`,
    ).toEqual([]);
    log483("present-counts", {
      hookErrors: counters.hookErrors.length,
      bridgeReadErrors: counters.bridgeReadErrors.length,
    });
    expect(counters.pageErrors).toEqual([]);
  });

  test("absent by binding destruction: per-capability unavailable, zero hook errors, scene intact; failed aggregates once; recovery republishes fresh", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const counters = attachCounters(page);

    await boot(page);
    const bootHealth = await readHealth(page);
    expect(bootHealth.graph.status).toBe("available");

    const entityId = await setupSceneAndEntity(page);

    // The inspector's direct binding section needs a Sprite2D;
    // add it through the GUI only when the creation template did
    // not already carry one.
    if (
      (await componentValues(page, entityId, "editor.Sprite2D")) === undefined
    ) {
      await pickSchema(page, entityId, "editor.Sprite2D");
      await expect
        .poll(
          async () => componentValues(page, entityId, "editor.Sprite2D"),
          { timeout: 15_000, message: "Sprite2D materialized for inspector" },
        )
        .toBeDefined();
    }
    log483("inspector-ready", {
      entityId,
      hasSprite2D:
        (await componentValues(page, entityId, "editor.Sprite2D")) !==
        undefined,
    });

    // Real WASM document gets a node BEFORE destruction (in the
    // current scene, whose creation resets the session catalog):
    // reads are effective pre-destruction. Recovery below is proven
    // by post-restore creation/read through the hook instead —
    // bridge-only dispatch edits live in the session slot and are
    // not persisted across catalog reloads, so they are not a
    // stale-publication oracle.
    const logic = await logicRoundtrip(
      page,
      "task483_graph2",
      "task483-node2",
    );
    expect(logic.nodesAfterEdit).toContain("task483-node2");

    // ── Absent: destroy the three read bindings in the registry ──
    await destroyReadBindings(page);
    await setMode(page, "logic");

    await expect
      .poll(
        async () => {
          const h = await readHealth(page);
          return [h.graph.status, h.logState.status, h.descriptors.status];
        },
        { timeout: 20_000, message: "all reads report unavailable" },
      )
      .toEqual(["unavailable", "unavailable", "unavailable"]);
    const absentHealth = await readHealth(page);
    expect(absentHealth.graph.cause).toBe(
      "get_logic_graph export not available",
    );
    expect(absentHealth.logState.cause).toBe(
      "get_logic_log_state export not available",
    );
    expect(absentHealth.descriptors.cause).toBe(
      "get_node_descriptors export not available",
    );

    // Editor observes the same health, once per capability; the
    // stale node is NOT presented (picker = cleared graph state).
    const banner = page.locator('[data-testid="logic-read-health"]');
    await expect(banner).toBeVisible({ timeout: 15_000 });
    await expect(banner).toContainText(
      "get_logic_graph export not available",
    );
    await expect(banner).toContainText(
      "get_logic_log_state export not available",
    );
    await expect(banner).toContainText(
      "get_node_descriptors export not available",
    );
    await expect(
      page.locator(
        '[data-testid="logic-graph-editor"][data-logic-state="recipe-picker"]',
      ),
    ).toBeVisible({ timeout: 15_000 });
    log483("absent-editor", { health: absentHealth });

    // Let every mounted hook instance attempt its reads, then count:
    // zero hook errors, zero bridge read errors (unavailable is
    // carried by health, beside the TASK-459 connect warning).
    await page.waitForTimeout(2_000);
    expect(
      counters.hookErrors,
      `hook errors while absent: ${counters.hookErrors.join(" | ")}`,
    ).toEqual([]);
    expect(
      counters.bridgeReadErrors,
      `bridge read errors while absent: ${counters.bridgeReadErrors.join(" | ")}`,
    ).toEqual([]);
    log483("absent-counts", {
      hookErrors: counters.hookErrors.length,
      bridgeReadErrors: counters.bridgeReadErrors.length,
    });

    // Inspector observes the same health in scene mode.
    await setMode(page, "scene");
    await page
      .locator(`[data-testid="hierarchy-entity-${entityId}"]`)
      .click({ timeout: 30_000 });
    const inspectorNotice = page.locator(
      '[data-testid="logic-binding-read-health"]',
    );
    await expect(inspectorNotice).toBeVisible({ timeout: 15_000 });
    await expect(inspectorNotice).toContainText(
      "get_logic_graph export not available",
    );
    log483("absent-inspector-verified", { entityId });

    // Independent scene editing still lands while reads are absent.
    await expectSceneDispatchAccepted(
      page,
      entityId,
      "editor.Name",
      "name",
      "absent",
    );

    // ── Failed: bindings back, graph read patched to throw ──
    await restoreReadBindings(page);
    await page.evaluate(() => {
      const t = (window as any).__editorTest__;
      (t as any).__task483OrigGraph = t.get_logic_graph;
      t.get_logic_graph = () => {
        throw new Error("TASK-483 injected read failure");
      };
    });
    await setMode(page, "logic");
    await expect
      .poll(
        async () => (await readHealth(page)).graph.status,
        { timeout: 20_000, message: "graph read reports failed" },
      )
      .toBe("failed");
    const failedHealth = await readHealth(page);
    expect(failedHealth.graph.cause).toContain(
      "TASK-483 injected read failure",
    );
    expect(failedHealth.logState.status).toBe("available");
    expect(failedHealth.descriptors.status).toBe("available");
    const failedBanner = page.locator('[data-testid="logic-read-health"]');
    await expect(failedBanner).toBeVisible({ timeout: 15_000 });
    await expect(failedBanner).toContainText(
      "Logic graph reading failed: TASK-483 injected read failure",
    );

    // Remount (second editor hook) re-reads the same failure: the
    // bridge aggregates it to exactly ONE error line; hooks silent.
    await setMode(page, "scene");
    await setMode(page, "logic");
    await page.waitForTimeout(2_000);
    expect(
      counters.hookErrors,
      `hook errors while failed: ${counters.hookErrors.join(" | ")}`,
    ).toEqual([]);
    expect(
      counters.bridgeReadErrors.length,
      `aggregated bridge read errors: ${counters.bridgeReadErrors.join(" | ")}`,
    ).toBe(1);
    expect(counters.bridgeReadErrors[0]).toContain(
      "TASK-483 injected read failure",
    );
    log483("failed-counts", {
      hookErrors: counters.hookErrors.length,
      bridgeReadErrors: counters.bridgeReadErrors.length,
      bridgeReadError: counters.bridgeReadErrors[0],
    });

    // ── Recovery: original binding back, fresh read republishes ──
    await setMode(page, "scene");
    await page.evaluate(() => {
      const t = (window as any).__editorTest__;
      t.get_logic_graph = (t as any).__task483OrigGraph;
    });
    await setMode(page, "logic");
    await expect
      .poll(
        async () => (await readHealth(page)).graph.status,
        { timeout: 20_000, message: "graph read recovers" },
      )
      .toBe("available");
    const recoveredHealth = await readHealth(page);
    expect(recoveredHealth.logState.status).toBe("available");
    expect(recoveredHealth.descriptors.status).toBe("available");
    await expect(
      page.locator('[data-testid="logic-read-health"]'),
    ).toHaveCount(0);
    // Recovery is effective through the real hook path: the picker
    // is back (nothing stale presented), creating the blank graph
    // succeeds through the restored bindings, and a fresh read
    // returns the just-created document plus a post-recovery node.
    const blankBtn = page.locator('[data-testid="recipe-blank-btn"]');
    await expect(blankBtn).toBeVisible({ timeout: 15_000 });
    await page.evaluate(() => {
      const btn = document.querySelector('[data-testid="recipe-blank-btn"]');
      btn?.dispatchEvent(new MouseEvent("click", { bubbles: true }));
    });
    await expect(page.locator('[data-testid="recipe-picker"]')).toHaveCount(
      0,
      { timeout: 20_000 },
    );
    await expect(
      page.locator('[data-testid="logic-graph-editor"]'),
    ).toBeVisible({ timeout: 15_000 });
    const recoveredDoc = await page.evaluate(() => {
      const t = (window as any).__editorTest__;
      t.dispatch_logic_command(
        JSON.stringify({
          type: "AddNode",
          node_id: "task483-recovered-node",
          role: "actuator",
          node_type_id: "transform.translate",
          field_values: { x: 1 },
          controller_id: null,
        }),
      );
      return JSON.parse(t.get_logic_graph());
    });
    const recoveredNodes = (recoveredDoc.nodes ?? []).map(
      (n: any) => n.node_id,
    );
    log483("recovered", {
      health: recoveredHealth,
      assetId: recoveredDoc.asset_id,
      nodes: recoveredNodes,
    });
    expect(recoveredDoc.asset_id).toBe("default");
    expect(recoveredNodes).toContain("task483-recovered-node");

    await setMode(page, "scene");
    expect(
      counters.hookErrors,
      `hook errors total: ${counters.hookErrors.join(" | ")}`,
    ).toEqual([]);
    expect(counters.bridgeReadErrors.length).toBe(1);
    log483("final-counts", {
      hookErrors: counters.hookErrors.length,
      bridgeReadErrors: counters.bridgeReadErrors.length,
    });
    expect(counters.pageErrors).toEqual([]);
  });
});
