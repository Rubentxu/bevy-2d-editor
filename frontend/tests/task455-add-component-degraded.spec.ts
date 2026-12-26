import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { snapshot, dismissOnboardingIfVisible } from "./helpers/canonical-ui";

/**
 * TASK-455 (E-014) — Add Component under the exact degraded-startup
 * symptom from the course QA take: `get_logic_graph` failing on
 * every call (the polling-loop errors), driven through the real
 * GUI on the real WASM build via the TASK-329 spec seam
 * (`window.__editorTest__` accessors delegate to the live bridge
 * registry the gateway calls).
 *
 * Characterization lanes, same page/entity, no reload:
 * - Lane A (logic lane only): `get_logic_graph` throws on every
 *   call while scene dispatch stays intact. Invariant under test:
 *   the pick is NEVER a silent no-op — it either really lands
 *   (card + document, no error) or it fails visibly (error toast,
 *   no card, document unchanged). The observed branch, button
 *   enabled state, `get_logic_graph` call count and console-error
 *   count are logged as TASK455[characterization].
 * - Lane B (bridge degraded): `get_logic_graph` still throws AND
 *   the `dispatch_command` binding is absent. AC1: the pick shows
 *   the explicit unavailable error, renders NO card, and the
 *   document is byte-identical afterwards.
 * - Recovery: both bindings restored; the same pick succeeds
 *   without reloading the page (card + document, no error). AC2.
 *
 * Config: playwright.task455.config.ts (own port 53155).
 */

const WASM_LOAD_TIMEOUT = 120_000;

function log455(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK455[${name}] ` + JSON.stringify(data));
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
      typeof (window as any).__setEditorMode === "function",
    undefined,
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await dismissOnboardingIfVisible(page);
}

/** Fill the open prompt dialog and confirm (442 pattern). */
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
  await submitPromptStep(page, "New Scene", "Task455 Main");
  await expect(
    page.locator('[data-testid="scene-tab-Task455 Main"]'),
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
  log455("entity-created", { entityId });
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

async function logicCallCount(page: Page): Promise<number> {
  return page.evaluate(
    () => (window as any).__task455LogicCalls ?? 0,
  );
}

/** Inject the degraded logic lane: every get_logic_graph call throws. */
async function injectLogicDegraded(page: Page): Promise<void> {
  await page.evaluate(() => {
    const t = (window as any).__editorTest__;
    (window as any).__task455Saved = {
      get_logic_graph: t.get_logic_graph,
      dispatch_command: t.dispatch_command,
    };
    (window as any).__task455LogicCalls = 0;
    t.get_logic_graph = () => {
      (window as any).__task455LogicCalls += 1;
      throw new Error(
        "injected TASK-455 degraded get_logic_graph polling failure",
      );
    };
  });
}

test.describe("TASK-455 Add Component under degraded bridge (E-014)", () => {
  test("AC1+AC2: degraded pick errors visibly without mutating; recovery without reload works", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));
    const consoleErrors: string[] = [];
    page.on("console", (msg) => {
      if (msg.type() === "error") consoleErrors.push(msg.text());
    });

    await boot(page);
    const entityId = await setupSceneAndEntity(page);
    const addBtn = page.locator(
      `[data-testid="add-component-btn-${entityId}"]`,
    );
    await injectLogicDegraded(page);

    // ── Lane A: logic lane degraded only, scene dispatch intact ──
    consoleErrors.length = 0;
    const laneADisabled = await addBtn.isDisabled();
    const laneABefore = JSON.stringify(await snapshot(page));
    await pickSchema(page, entityId, "editor.Name");

    // Observe the branch: real success (card) XOR visible error.
    // A third outcome (neither, after settling) is the E-014
    // silent no-op and fails the invariant below.
    let laneABranch: "success" | "error" | "silent-noop" = "silent-noop";
    let laneAToastText = "";
    await expect
      .poll(
        async () => {
          const card = await page
            .locator('[data-testid="component-editor.Name"]')
            .count();
          const toast = page.locator('[data-testid="toast-error"]');
          const toastCount = await toast.count();
          laneAToastText =
            toastCount > 0 ? ((await toast.first().textContent()) ?? "") : "";
          if (card > 0) {
            laneABranch = "success";
            return "success";
          }
          if (toastCount > 0) {
            laneABranch = "error";
            return "error";
          }
          return "pending";
        },
        { timeout: 15_000, intervals: [500] },
      )
      .not.toBe("pending")
      .catch(() => undefined);

    const laneACalls = await logicCallCount(page);
    const laneAValues = await componentValues(page, entityId, "editor.Name");
    const laneAConsoleErrors = consoleErrors.filter((c) =>
      c.includes("get_logic_graph"),
    ).length;
    log455("characterization", {
      laneA: {
        buttonDisabled: laneADisabled,
        branch: laneABranch,
        getLogicGraphCalls: laneACalls,
        getLogicGraphConsoleErrors: laneAConsoleErrors,
        documentHasEditorName: laneAValues !== undefined,
        toastText: laneAToastText || null,
      },
    });
    // E-014 invariant: never a silent no-op; success is real
    // (document verified) and failure is visible (handled in B).
    expect(
      laneABranch,
      "Lane A must not be a silent no-op (no card, no error)",
    ).not.toBe("silent-noop");
    if (laneABranch === "success") {
      expect(laneAValues, "success branch must materialize in document").toHaveProperty(
        "name",
      );
      await expect(page.locator('[data-testid="toast-error"]')).toHaveCount(0);
    } else {
      expect(laneAValues).toBeUndefined();
      expect(JSON.stringify(await snapshot(page))).toBe(laneABefore);
      await expect(
        page.locator('[data-testid="component-editor.Name"]'),
      ).toHaveCount(0);
    }

    // ── Lane B: bridge degraded (dispatch binding absent) ───────
    await page.evaluate(() => {
      (window as any).__editorTest__.dispatch_command = undefined;
    });
    const laneBDisabled = await addBtn.isDisabled();
    const laneBBefore = JSON.stringify(await snapshot(page));
    await pickSchema(page, entityId, "editor.Visible");
    const toastB = page.locator('[data-testid="toast-error"]');
    await expect(toastB).toBeVisible({ timeout: 15_000 });
    const laneBToastText = (await toastB.first().textContent()) ?? "";
    expect(laneBToastText).toContain("Add component unavailable");
    expect(laneBToastText).toContain("export not available");
    await expect(
      page.locator('[data-testid="component-editor.Visible"]'),
    ).toHaveCount(0);
    const laneBAfter = JSON.stringify(await snapshot(page));
    expect(
      laneBAfter,
      "document must be intact after degraded pick",
    ).toBe(laneBBefore);
    const laneBCalls = await logicCallCount(page);
    log455("laneB-degraded", {
      buttonDisabled: laneBDisabled,
      toastText: laneBToastText,
      getLogicGraphCallsTotal: laneBCalls,
      documentIntact: laneBAfter === laneBBefore,
    });

    // ── Recovery: bindings restored, same pick, no reload ───────
    await page.evaluate(() => {
      const t = (window as any).__editorTest__;
      const saved = (window as any).__task455Saved;
      t.get_logic_graph = saved.get_logic_graph;
      t.dispatch_command = saved.dispatch_command;
    });
    await pickSchema(page, entityId, "editor.Visible");
    await expect(
      page.locator('[data-testid="component-editor.Visible"]'),
    ).toBeVisible({ timeout: 30_000 });
    await expect
      .poll(async () => componentValues(page, entityId, "editor.Visible"), {
        timeout: 15_000,
        message: "editor.Visible materialized after recovery",
      })
      .toBeDefined();
    await expect
      .poll(async () => page.locator('[data-testid="toast-error"]').count(), {
        timeout: 15_000,
        message: "error toast auto-dismissed after recovery",
      })
      .toBe(0);
    log455("recovered", {
      entityId,
      values: await componentValues(page, entityId, "editor.Visible"),
    });

    expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);
  });
});
