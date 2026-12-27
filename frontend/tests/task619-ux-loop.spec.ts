import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { snapshot, dismissOnboardingIfVisible } from "./helpers/canonical-ui";

/**
 * TASK-619 (QA-02) — GUI lane of create -> play -> correct -> export
 * plus the E-014 degraded-bridge line, on one page/session, with
 * per-line timing/action/block/recovery capture. Reuses the proven
 * TASK-455 (E-014) and TASK-71 (export dialog) harnesses; it does
 * not duplicate their assertions — it sequences the loop on a
 * GUI-created scene and logs TASK619[line] JSON per step.
 *
 * Lines (same revision, one run):
 *  1 crear:    New Scene prompt + Add Entity via real controls;
 *              effect observed in the document snapshot.
 *  2 jugar:    runtime-preview-inspector surface reachable with no
 *              new page errors. Tick-level play is NOT_Run here by
 *              design (agent lane play-scene + TASK-555 cover
 *              ticks); a surface-only line never counts as played.
 *  3 corregir: add editor.Visible via the real picker (effect in
 *              document), Ctrl+Z removes it, Ctrl+Y restores it —
 *              each step observed in the snapshot.
 *  4 exportar: File -> Export Rust... real menu path; modal +
 *              generated source + download button observed; close
 *              via the real Close button.
 *  5 E-014:    logic lane degraded + dispatch absent -> pick is
 *              blocked with the explicit unavailable toast, no
 *              card, document byte-identical; bindings restored ->
 *              same pick lands without reload (recovery).
 *
 * No fixed waits (TASK-332 hygiene): every wait is a signal poll.
 * Run: cd frontend && npx playwright test \
 *   tests/task619-ux-loop.spec.ts \
 *   --config=playwright.task619.config.ts --workers=1
 * @full-equivalent — needs the WASM engine via the dev server.
 */

const WASM_LOAD_TIMEOUT = 120_000;

function log619(line: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK619[${line}] ` + JSON.stringify(data));
}

interface LineTimer { line: string; t0: number; actions: number }
function startLine(line: string): LineTimer {
  return { line, t0: Date.now(), actions: 0 };
}
function endLine(t: LineTimer, status: string, extra: Record<string, unknown> = {}): void {
  log619(t.line, { status, ms: Date.now() - t.t0, actions: t.actions, ...extra });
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

/** Fill the open prompt dialog and confirm (TASK-455 pattern). */
async function submitPromptStep(page: Page, title: string, value: string): Promise<void> {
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

async function pickSchema(page: Page, entityId: string, typeId: string): Promise<void> {
  await page.locator(`[data-testid="add-component-btn-${entityId}"]`).click();
  await page.locator(`[data-testid="add-schema-${typeId}"]`).click();
}

/** Open File -> Export Rust... via the real menu (TASK-71 pattern). */
async function openExport(page: Page): Promise<void> {
  const dismiss = page.locator('[data-testid="onboarding-dismiss-btn"]');
  if (await dismiss.isVisible().catch(() => false)) {
    await dismiss.click().catch(() => undefined);
  }
  const exportBtn = page.locator('[data-testid="export-rs-btn"]');
  await expect
    .poll(
      async () => {
        if (await exportBtn.isVisible()) return true;
        await page
          .locator('[data-testid="menu-file"] .menu-trigger')
          .click({ timeout: 5_000 })
          .catch(() => undefined);
        return exportBtn.isVisible();
      },
      { timeout: 30_000 },
    )
    .toBe(true);
  await exportBtn.click({ timeout: 15_000 });
  await expect(page.locator('[data-testid="export-rs-modal"]')).toBeVisible({
    timeout: 10_000,
  });
}

test.describe("TASK-619 UX loop GUI + E-014 (QA-02)", () => {
  test("crear -> jugar(surface) -> corregir -> exportar -> E-014 block/recovery", async ({ page }) => {
    test.setTimeout(600_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));
    const consoleErrors: string[] = [];
    page.on("console", (msg) => {
      if (msg.type() === "error") consoleErrors.push(msg.text());
    });

    // ── boot (cold in this process; compare across invocations) ──
    const bootTimer = startLine("boot");
    await boot(page);
    bootTimer.actions = 1;
    endLine(bootTimer, "PASS");

    // ── L1 crear ──────────────────────────────────────────────────
    const createTimer = startLine("L1-crear");
    await page.locator('[data-testid="scene-tab-new-btn"]').click();
    createTimer.actions++;
    await submitPromptStep(page, "New Scene", "Task619 Main");
    createTimer.actions++;
    await expect(
      page.locator('[data-testid="scene-tab-Task619 Main"]'),
    ).toBeVisible({ timeout: 10_000 });
    await page.locator('[data-testid="add-entity-btn"]').click();
    createTimer.actions++;
    await page.waitForFunction(
      () => {
        const doc = JSON.parse((window as any).__editorTest__.get_scene_snapshot());
        return doc.entities.length === 1;
      },
      undefined,
      { timeout: 10_000 },
    );
    const entityId = (await snapshot(page)).entities[0].id;
    const row = page.locator(`[data-testid="hierarchy-entity-${entityId}"]`);
    await expect(row).toBeVisible({ timeout: 30_000 });
    await row.click({ timeout: 30_000 });
    createTimer.actions++;
    endLine(createTimer, "PASS", { entityId });

    // ── L2 jugar (preview surface only; ticks NOT_RUN here) ───────
    const playTimer = startLine("L2-jugar-surface");
    const errorsBefore = consoleErrors.length;
    await expect(
      page.locator('[data-testid="runtime-preview-inspector"]'),
    ).toBeVisible({ timeout: 15_000 });
    playTimer.actions++;
    endLine(playTimer, "PASS_SURFACE_ONLY", {
      newConsoleErrors: consoleErrors.length - errorsBefore,
      ticks: "NOT_RUN in GUI lane (agent play-scene lane covers ticks)",
    });

    // ── L3 corregir: add Visible, undo, redo (all observed) ───────
    const fixTimer = startLine("L3-corregir");
    await pickSchema(page, entityId, "editor.Visible");
    fixTimer.actions += 2;
    await expect
      .poll(async () => componentValues(page, entityId, "editor.Visible"), {
        timeout: 15_000,
        message: "editor.Visible materialized after GUI pick",
      })
      .toBeDefined();
    await page.keyboard.press("Control+z");
    fixTimer.actions++;
    await expect
      .poll(async () => componentValues(page, entityId, "editor.Visible"), {
        timeout: 15_000,
        message: "undo removed editor.Visible from document",
      })
      .toBeUndefined();
    await page.keyboard.press("Control+y");
    fixTimer.actions++;
    await expect
      .poll(async () => componentValues(page, entityId, "editor.Visible"), {
        timeout: 15_000,
        message: "redo restored editor.Visible in document",
      })
      .toBeDefined();
    endLine(fixTimer, "PASS", {
      values: await componentValues(page, entityId, "editor.Visible"),
    });

    // ── L4 exportar (real File menu path) ─────────────────────────
    const exportTimer = startLine("L4-exportar");
    await openExport(page);
    exportTimer.actions += 2;
    const source = page.locator('[data-testid="export-rs-source"]');
    await expect(source).toBeVisible({ timeout: 15_000 });
    await expect
      .poll(async () => (await source.inputValue()).length, { timeout: 15_000 })
      .toBeGreaterThan(100);
    await expect(
      page.locator('[data-testid="export-rs-download-btn"]'),
    ).toBeVisible({ timeout: 15_000 });
    exportTimer.actions += 2;
    const sourceLen = (await source.inputValue()).length;
    await page.locator('[data-testid="export-rs-close-btn"]').click({ timeout: 15_000 });
    exportTimer.actions++;
    await expect(page.locator('[data-testid="export-rs-modal"]')).toHaveCount(0, {
      timeout: 10_000,
    });
    endLine(exportTimer, "PASS", { sourceChars: sourceLen });

    // ── L5 E-014: degraded block + recovery without reload ────────
    const e014Timer = startLine("L5-E014");
    await page.evaluate(() => {
      const t = (window as any).__editorTest__;
      (window as any).__task619Saved = {
        get_logic_graph: t.get_logic_graph,
        dispatch_command: t.dispatch_command,
      };
      t.get_logic_graph = () => {
        throw new Error("injected TASK-619 degraded get_logic_graph failure");
      };
      t.dispatch_command = undefined;
    });
    const before = JSON.stringify(await snapshot(page));
    await pickSchema(page, entityId, "editor.Locked");
    e014Timer.actions += 2;
    const toast = page.locator('[data-testid="toast-error"]');
    await expect(toast).toBeVisible({ timeout: 15_000 });
    const toastText = (await toast.first().textContent()) ?? "";
    expect(toastText).toContain("Add component unavailable");
    expect(toastText).toContain("export not available");
    await expect(
      page.locator('[data-testid="component-editor.Locked"]'),
    ).toHaveCount(0);
    const afterBlock = JSON.stringify(await snapshot(page));
    expect(afterBlock, "document intact after E-014 block").toBe(before);
    log619("L5-E014-block", { toastText, documentIntact: afterBlock === before });

    await page.evaluate(() => {
      const t = (window as any).__editorTest__;
      const saved = (window as any).__task619Saved;
      t.get_logic_graph = saved.get_logic_graph;
      t.dispatch_command = saved.dispatch_command;
    });
    await pickSchema(page, entityId, "editor.Locked");
    e014Timer.actions += 2;
    await expect(
      page.locator('[data-testid="component-editor.Locked"]'),
    ).toBeVisible({ timeout: 30_000 });
    await expect
      .poll(async () => componentValues(page, entityId, "editor.Locked"), {
        timeout: 15_000,
        message: "editor.Locked materialized after recovery (no reload)",
      })
      .toBeDefined();
    await expect
      .poll(async () => page.locator('[data-testid="toast-error"]').count(), {
        timeout: 15_000,
        message: "error toast auto-dismissed after recovery",
      })
      .toBe(0);
    endLine(e014Timer, "PASS", { recoveredWithoutReload: true });

    expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);
  });
});
