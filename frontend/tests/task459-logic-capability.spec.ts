import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { snapshot, dismissOnboardingIfVisible } from "./helpers/canonical-ui";

/**
 * TASK-459 — logic capability detected in the loaded WASM module,
 * crossed with scene dispatch accepted/rejected, on the real WASM
 * artifact through the real GUI (TASK-329/442 degradation seam):
 *
 * Cell present+accepted: capability reports available, a real
 *   logic create/open/dispatch/undo roundtrip works through the
 *   bridge, and a GUI Add Component lands card+field+document.
 * Cell present+rejected: capability reports available; a scene
 *   dispatch throwing explicit code `invalid_input` whose text
 *   matches the legacy unavailable wording keeps the rejection
 *   lane — toast says "failed", never "unavailable" — no card,
 *   document unchanged.
 * Cell absent+accepted: with two interior logic exports stripped
 *   from the served glue module, capability reports unavailable
 *   naming them, ONE episode warning fires at connect (never per
 *   call), the stripped bindings are absent (not callable-looking
 *   wrappers over `undefined`), and independent scene editing
 *   still lands card+field+document.
 * Cell absent+rejected: same explicit-code rejection still reads
 *   "failed" while logic is unavailable; document unchanged.
 * Recovery: unstripping the module and reloading restores the
 *   capability with no unavailable warning.
 *
 * Config: playwright.task459.config.ts (own port 53159).
 */

const WASM_LOAD_TIMEOUT = 120_000;

function log459(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK459[${name}] ` + JSON.stringify(data));
}

async function boot(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.waitForFunction(
    () =>
      typeof (window as any).__editorTest__.get_scene_snapshot === "function" &&
      typeof (window as any).__editorTest__.getLogicCapability === "function" &&
      typeof (window as any).__setEditorMode === "function",
    undefined,
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await dismissOnboardingIfVisible(page);
}

/** Fill the open prompt dialog and confirm (task442 pattern). */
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
  await submitPromptStep(page, "New Scene", "Task459 Main");
  await expect(
    page.locator('[data-testid="scene-tab-Task459 Main"]'),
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
  log459("entity-created", { entityId });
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

async function logicCapability(page: Page) {
  return page.evaluate(() =>
    (window as any).__editorTest__.getLogicCapability(),
  );
}

/**
 * Patch the registry scene-dispatch binding (TASK-329 seam) to throw
 * the core's typed rejection shape with an explicit non-absence
 * code whose message matches the legacy unavailable wording.
 */
async function patchSceneDispatchRejected(page: Page): Promise<void> {
  await page.evaluate(() => {
    const t = (window as any).__editorTest__;
    (t as any).__task459OrigDispatch = t.dispatch_command;
    t.dispatch_command = () => {
      throw new Error(
        JSON.stringify({
          code: "invalid_input",
          message:
            "dispatch_command export not available: core rejected the input",
        }),
      );
    };
  });
}

async function restoreSceneDispatch(page: Page): Promise<void> {
  await page.evaluate(() => {
    const t = (window as any).__editorTest__;
    t.dispatch_command = (t as any).__task459OrigDispatch;
  });
}

/**
 * Rejected-cell assertions: explicit code beats legacy text, so
 * the toast reports a failure (never "unavailable"), no card
 * renders, and the document gains no such component.
 */
async function expectSceneDispatchRejected(
  page: Page,
  entityId: string,
  typeId: string,
  cell: string,
): Promise<void> {
  await patchSceneDispatchRejected(page);
  try {
    await pickSchema(page, entityId, typeId);
    const toast = page.locator('[data-testid="toast-error"]');
    await expect(toast).toBeVisible({ timeout: 15_000 });
    await expect(toast).toContainText(
      "Add component failed: dispatch_command export not available: core rejected the input",
    );
    await expect(toast).not.toContainText("unavailable");
    await expect(
      page.locator(`[data-testid="component-${typeId}"]`),
    ).toHaveCount(0);
    expect(
      await componentValues(page, entityId, typeId),
      `${cell}: rejected dispatch left document unchanged`,
    ).toBeUndefined();
    log459(`${cell}-rejected-verified`, { entityId, typeId });
  } finally {
    await restoreSceneDispatch(page);
  }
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
  log459(`${cell}-accepted-verified`, {
    entityId,
    typeId,
    values: await componentValues(page, entityId, typeId),
  });
}

test.describe("TASK-459 logic capability detection x dispatch outcome", () => {
  test("present: real logic dispatch accepted + scene accepted; explicit-code rejection preserved", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await boot(page);

    // Capability detected at connect on the real module.
    const cap = await logicCapability(page);
    expect(cap.available, `capability: ${JSON.stringify(cap)}`).toBe(true);
    expect(cap.missing).toEqual([]);
    const bindingTypes = await page.evaluate(() => {
      const t = (window as any).__editorTest__;
      return {
        dispatch_logic_command: typeof t.dispatch_logic_command,
        redo_logic: typeof t.redo_logic,
        get_logic_graph: typeof t.get_logic_graph,
      };
    });
    expect(bindingTypes).toEqual({
      dispatch_logic_command: "function",
      redo_logic: "function",
      get_logic_graph: "function",
    });
    log459("present-capability", { cap });

    // Real logic roundtrip through the bridge (accepted dispatch):
    // create -> open -> AddNode -> visible -> undo -> gone.
    const logic = await page.evaluate(async () => {
      const t = (window as any).__editorTest__;
      t.create_logic_graph_asset("task459_graph", "logic/task459");
      // The catalog registration settles asynchronously (task18
      // pattern): wait until the graph is listed before opening,
      // otherwise dispatch reports "No logic graph open".
      let listed = false;
      for (let i = 0; i < 50 && !listed; i++) {
        const entries = JSON.parse(t.list_logic_graph_assets());
        listed = (entries as any[]).some(
          (e: any) => e.asset_id === "task459_graph",
        );
        if (!listed) await new Promise((r) => setTimeout(r, 100));
      }
      if (!listed) throw new Error("created graph never entered the catalog");
      t.open_logic_graph_asset("task459_graph");
      t.dispatch_logic_command(
        JSON.stringify({
          type: "AddNode",
          node_id: "task459-node",
          role: "actuator",
          node_type_id: "transform.translate",
          field_values: { x: 1 },
          controller_id: null,
        }),
      );
      const afterEdit = JSON.parse(t.get_logic_graph());
      t.undo_logic();
      const afterUndo = JSON.parse(t.get_logic_graph());
      return {
        nodesAfterEdit: (afterEdit.nodes ?? []).map((n: any) => n.node_id),
        nodesAfterUndo: (afterUndo.nodes ?? []).map((n: any) => n.node_id),
      };
    });
    expect(logic.nodesAfterEdit).toContain("task459-node");
    expect(logic.nodesAfterUndo).not.toContain("task459-node");
    log459("present-logic-accepted", logic);

    const entityId = await setupSceneAndEntity(page);

    // Cell present+accepted: GUI scene dispatch lands.
    await expectSceneDispatchAccepted(
      page,
      entityId,
      "editor.Name",
      "name",
      "present",
    );
    await expect(page.locator('[data-testid="toast-error"]')).toHaveCount(0);

    // Cell present+rejected: explicit code wins over legacy text.
    await expectSceneDispatchRejected(
      page,
      entityId,
      "editor.Visible",
      "present",
    );

    expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);
  });

  test("absent: stripped interior exports warn once per episode, scene editing independent, recovery on reload", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));
    const unavailableWarnings: string[] = [];
    page.on("console", (msg) => {
      const text = msg.text();
      if (
        msg.type() === "warning" &&
        text.includes("Logic capability unavailable")
      ) {
        unavailableWarnings.push(text);
      }
    });

    // Simulate an incomplete module on the real artifact: strip
    // two interior logic exports from the served wasm-bindgen glue
    // (`export function X(` -> `function X( removes the ESM export;
    // the functions themselves stay defined but unreachable).
    let stripped = 0;
    await page.route("**/editor_application.js*", async (route) => {
      const response = await route.fetch();
      let body = await response.text();
      for (const name of ["dispatch_logic_command", "redo_logic"]) {
        const needle = `export function ${name}(`;
        if (body.includes(needle)) {
          body = body.replace(needle, `function ${name}(`);
          stripped += 1;
        }
      }
      await route.fulfill({ response, body });
    });

    await boot(page);
    expect(stripped, "both interior exports stripped from glue").toBe(2);

    // Detection at connect: capability unavailable naming both
    // stripped exports; their bindings are ABSENT (no callable
    // exterior over a missing interior), while a surviving logic
    // export stays registered (per-export granularity).
    const cap = await logicCapability(page);
    expect(cap.available, `capability: ${JSON.stringify(cap)}`).toBe(false);
    expect(cap.missing).toContain("dispatch_logic_command");
    expect(cap.missing).toContain("redo_logic");
    const bindingTypes = await page.evaluate(() => {
      const t = (window as any).__editorTest__;
      return {
        dispatch_logic_command: typeof t.dispatch_logic_command,
        redo_logic: typeof t.redo_logic,
        get_logic_graph: typeof t.get_logic_graph,
      };
    });
    expect(bindingTypes.dispatch_logic_command).toBe("undefined");
    expect(bindingTypes.redo_logic).toBe("undefined");
    expect(bindingTypes.get_logic_graph).toBe("function");
    log459("absent-capability", { cap, bindingTypes });

    // Episode notice: exactly one warning at connect, and probing
    // the capability repeatedly does not re-warn.
    await expect
      .poll(() => unavailableWarnings.length, {
        timeout: 10_000,
        message: "single episode warning at connect",
      })
      .toBe(1);
    await logicCapability(page);
    await logicCapability(page);
    await page.evaluate(() => {
      const t = (window as any).__editorTest__;
      // Absent binding: nothing callable to invoke (no TypeError
      // masquerading as a function); optional-call is a no-op.
      t.dispatch_logic_command?.('{"type":"AddNode"}');
    });
    expect(
      unavailableWarnings.length,
      "episode warning fired once, not per probe/call",
    ).toBe(1);
    log459("absent-episode-warning", { count: unavailableWarnings.length });

    const entityId = await setupSceneAndEntity(page);

    // Cell absent+accepted: independent scene editing lands.
    await expectSceneDispatchAccepted(
      page,
      entityId,
      "editor.Name",
      "name",
      "absent",
    );

    // Cell absent+rejected: explicit code still reads "failed".
    await expectSceneDispatchRejected(
      page,
      entityId,
      "editor.Visible",
      "absent",
    );

    // Recovery: reconnect/reload with the complete module.
    await page.unroute("**/editor_application.js*");
    unavailableWarnings.length = 0;
    await page.reload();
    await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
      timeout: WASM_LOAD_TIMEOUT,
    });
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    await page.waitForFunction(
      () =>
        typeof (window as any).__editorTest__.getLogicCapability === "function",
      undefined,
      { timeout: WASM_LOAD_TIMEOUT },
    );
    const recovered = await logicCapability(page);
    expect(
      recovered.available,
      `recovered capability: ${JSON.stringify(recovered)}`,
    ).toBe(true);
    const recoveredType = await page.evaluate(
      () => typeof (window as any).__editorTest__.dispatch_logic_command,
    );
    expect(recoveredType).toBe("function");
    expect(
      unavailableWarnings.length,
      "no unavailable warning after recovery reload",
    ).toBe(0);
    log459("absent-recovered", { recovered });

    expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);
  });
});
