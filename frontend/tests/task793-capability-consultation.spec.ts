/**
 * task793-capability-consultation — TASK-793 AC1 witness.
 *
 * From the booted editor, the Playground panel's capability
 * consultation answers three separate questions for one id:
 * the published contract (inventory v4, generated catalog), the
 * availability in *this* browser session (ui-only entries are
 * visual-only actions), and the last effect this panel actually
 * checked (with document revision and cause). The axes must not
 * be conflated:
 *
 * - `rig.get` before any run: published with static `pass`
 *   evidence and session-available, yet last-effect `not-run`
 *   (static evidence is not a session effect) and its required
 *   permission is reported as granted by nothing.
 * - `editor.selectEntity`: published but visual-only (ui-only
 *   widget action, no protocol operation in any session).
 * - An unknown id: not in the published inventory; no contract
 *   is invented for it.
 * - After the starter flow (discover + snapshot steps over the
 *   shared Rust core, both `ok` in the report), consulting
 *   `playground.snapshot` shows a `pass` last effect citing the
 *   document revision observed after the run — while `rig.get`
 *   still reads `not-run`, because the starter flow never
 *   exercised the rig lane.
 *
 * Config: playwright.task793.config.ts (port 53793).
 * Run: npx playwright test --config=playwright.task793.config.ts --workers=1
 */

import { expect, test, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

const WASM_LOAD_TIMEOUT = 120_000;

function log793(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK793[${name}] ` + JSON.stringify(data));
}

async function bootToEditor(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: 60_000,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.waitForFunction(
    () =>
      typeof (window as any).__editorTest__.playground_run_graphic ===
        "function" &&
      typeof (window as any).__editorTest__.playground_snapshot_graphic ===
        "function",
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.waitForTimeout(1000);
}

async function consult(page: Page, id: string): Promise<void> {
  await page.getByTestId("pg-capability-query").fill(id);
  await page.getByTestId("pg-capability-consult").click();
}

test.describe("Playground capability consultation (TASK-793)", () => {
  test("published vs session vs last checked effect stay separate", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    await bootToEditor(page);
    await page.getByTestId("bottom-dock-tab-playground").click();
    await expect(page.getByTestId("playground-panel")).toBeVisible({
      timeout: 30_000,
    });
    await expect(page.getByTestId("pg-capability-consultation")).toBeVisible();

    // rig.get before any run: published + session-available, but
    // no effect checked in this session yet.
    await consult(page, "rig.get");
    await expect(page.getByTestId("pg-capability-result")).toBeVisible({
      timeout: 30_000,
    });
    await expect(page.getByTestId("pg-capability-published")).toContainText(
      "editor-scene-cli rig-get",
    );
    await expect(page.getByTestId("pg-capability-published")).toContainText(
      "project.read",
    );
    await expect(page.getByTestId("pg-capability-published")).toContainText(
      "grant nothing",
    );
    await expect(page.getByTestId("pg-capability-published")).toContainText(
      "pass",
    );
    await expect(page.getByTestId("pg-capability-session")).toContainText(
      "available",
    );
    await expect(page.getByTestId("pg-capability-last-effect")).toContainText(
      "not-run",
    );
    await expect(page.getByTestId("pg-capability-last-effect")).toContainText(
      "no checked effect",
    );
    log793("rig-before-run", { axis: "not-run-as-expected" });

    // UI-only action: published, but visual-only in this session.
    await consult(page, "editor.selectEntity");
    await expect(page.getByTestId("pg-capability-published")).toContainText(
      "ui-only",
    );
    await expect(page.getByTestId("pg-capability-session")).toContainText(
      "visual-only",
    );
    await expect(page.getByTestId("pg-capability-session")).toContainText(
      "no protocol operation",
    );
    await expect(page.getByTestId("pg-capability-last-effect")).toContainText(
      "not-run",
    );

    // Unknown id: nothing published, nothing invented.
    await consult(page, "unknown.capability");
    await expect(page.getByTestId("pg-capability-notfound")).toContainText(
      "Not in the published inventory",
    );
    await expect(page.getByTestId("pg-capability-notfound")).toContainText(
      "unknown.capability",
    );

    // Run the starter flow (discover + snapshot over the shared
    // Rust core) and read the report back from the panel.
    await page.getByTestId("pg-starter").click();
    await page.getByTestId("pg-run-flow").click();
    await expect(page.getByTestId("pg-report")).toContainText("completed", {
      timeout: 120_000,
    });
    await expect(page.getByTestId("pg-step-0-discover")).toContainText("ok");
    await expect(page.getByTestId("pg-step-1-snapshot")).toContainText("ok");

    // playground.snapshot now has a checked effect in this
    // session, citing the document revision after the run.
    await consult(page, "playground.snapshot");
    await expect(page.getByTestId("pg-capability-published")).toContainText(
      "playground-snapshot",
    );
    const snapshotEffect = page.getByTestId("pg-capability-last-effect");
    await expect(snapshotEffect).toContainText("pass");
    const effectText = await snapshotEffect.innerText();
    const revisionMatch = effectText.match(/revision:\s*(\S+)/);
    expect(
      revisionMatch?.[1] && revisionMatch[1] !== "—" && revisionMatch[1].length > 3,
      `checked effect must cite a real revision, got: ${effectText}`,
    ).toBe(true);
    log793("snapshot-effect", { text: effectText });

    // rig.get was never exercised by the starter flow: its
    // last-effect axis must still read not-run (no borrowing of
    // the snapshot pass, no upgrade from static evidence).
    await consult(page, "rig.get");
    await expect(page.getByTestId("pg-capability-last-effect")).toContainText(
      "not-run",
    );
    await expect(page.getByTestId("pg-capability-last-effect")).toContainText(
      "no checked effect",
    );
    log793("rig-after-starter", { axis: "still-not-run-as-expected" });
  });
});
