/**
 * task552-playground-language — TASK-552.
 *
 * Audit 2 evidence (/tmp/ux-audit-2/shots/20-playground.png):
 * the Playground opened with internal jargon ("Compose a flow
 * over the shared playground core (discover → experiment → …)")
 * and the no-generators state named no way forward. The
 * honesty was already correct (there is no generator install
 * control in this GUI); the friction was language and exit.
 *
 * Contract under test:
 *  - AC1: the panel opens with its goal in editor language
 *    (try ideas without changing the scene) and a visible
 *    first action (pg-first-action → Starter flow + Run flow),
 *    which runs end-to-end;
 *  - AC2: with no generators installed, the empty state says
 *    what is missing, why it is not installed from here, and
 *    the exact terminal step verified in
 *    kits/generators/README.md (`editor-scene-cli
 *    generator-install --project-dir <proj> --from
 *    kits/generators/platformer-native`), then Reload;
 *  - `not_run` keeps its contract token but is labelled
 *    "not run yet" in the report, the hints, and the snapshot
 *    NOT_RUN summary (regression: task269 asserts the raw
 *    `not_run` token and the exact empty-list option text).
 *
 * Config: playwright.task552.config.ts (port 53162).
 * Run: npx playwright test --config=playwright.task552.config.ts tests/task552-playground-language.spec.ts
 */

import { expect, test, type Page } from "@playwright/test";
import * as fs from "node:fs";
import * as path from "node:path";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

const WASM_LOAD_TIMEOUT = 120_000;
const INSTALL_COMMAND =
  "editor-scene-cli generator-install --project-dir <proj> --from kits/generators/platformer-native";

/** Same OPFS seed as task269: the browser equivalent of the
 * native generator-install record for the platformer kit. */
function generatorRecordJson(): string {
  const manifestPath = path.join(
    process.cwd(),
    "../kits/generators/platformer-native/generator.json",
  );
  const manifest = JSON.parse(fs.readFileSync(manifestPath, "utf8")) as unknown;
  return JSON.stringify({
    manifest,
    grants: { network: false, write_assets: false },
    trust: "local-authorized",
  });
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
        "function" &&
      typeof (window as any).opfs_save_file === "function" &&
      typeof (window as any).__editorTest__.rehydrate_project_store ===
        "function",
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.waitForTimeout(1000);
}

async function seedGenerator(page: Page): Promise<void> {
  const record = generatorRecordJson();
  await page.evaluate(async (recordJson) => {
    const w = window as any;
    await w.opfs_save_file(
      "generators/gen.platformer.fragment.generator.json",
      recordJson,
    );
    await (w as any).__editorTest__.rehydrate_project_store();
  }, record);
}

test.describe("Playground language (TASK-552)", () => {
  test("opens with goal + first action; empty generators give the exact install step; not_run is labelled", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    await bootToEditor(page);
    // Fresh profile: deliberately NO seedGenerator yet.

    await page.getByTestId("bottom-dock-tab-playground").click();
    const panel = page.getByTestId("playground-panel");
    await expect(panel).toBeVisible({ timeout: 30_000 });

    // AC1: goal in editor language, no internal jargon chain.
    await expect(panel).toContainText("without changing your scene");
    await expect(panel).not.toContainText("shared playground core");
    await expect(panel).not.toContainText("discover → experiment");
    const firstAction = page.getByTestId("pg-first-action");
    await expect(firstAction).toBeVisible();
    await expect(firstAction).toContainText("Starter flow");
    await expect(firstAction).toContainText("Run flow");

    // AC2: no generators — what is missing, why not here, exact step.
    const empty = page.getByTestId("pg-generators-empty");
    await expect(empty).toBeVisible({ timeout: 60_000 });
    await expect(empty).toContainText(
      "No generators installed in this project",
    );
    await expect(empty).toContainText("cannot install one");
    await expect(empty).toContainText("no install button here");
    await expect(empty).toContainText(INSTALL_COMMAND);
    await expect(empty).toContainText("Reload generators");
    await expect(page.getByTestId("pg-generator-hint")).toContainText(
      "not_run (not run yet)",
    );
    const describeError = page.getByTestId("pg-generator-describe-error");
    await expect(describeError).toBeVisible({ timeout: 60_000 });
    await expect(describeError).toContainText(
      "isn't installed in this project yet",
    );
    await expect(describeError).toContainText(INSTALL_COMMAND);

    // AC1 end-to-end: the named first action works as-is.
    await page.getByTestId("pg-starter").click();
    await page.getByTestId("pg-run-flow").click();
    await expect(page.getByTestId("pg-report")).toContainText("completed", {
      timeout: 60_000,
    });
    await expect(page.getByTestId("pg-step-0-discover")).toContainText("ok");
    await expect(page.getByTestId("pg-step-1-snapshot")).toContainText("ok");

    // With a generator installed (OPFS seed + Reload), the
    // experiment step stops typed not_run — labelled, not bare.
    await page.getByTestId("pg-clear").click();
    await seedGenerator(page);
    await page.getByTestId("pg-generator-reload").click();
    await expect(page.getByTestId("pg-generator-schema")).toBeVisible({
      timeout: 60_000,
    });
    await expect(page.getByTestId("pg-generators-empty")).toHaveCount(0);

    await page.getByTestId("pg-add-experiment").click();
    await page.getByTestId("pg-run-flow").click();
    const experimentStep = page.getByTestId("pg-step-0-run_experiment");
    await expect(experimentStep).toContainText("not_run", {
      timeout: 60_000,
    });
    await expect(experimentStep).toContainText("not run yet");

    // Snapshot NOT_RUN surfaces keep their lines, with a
    // plain-language heading.
    const snapshotView = page.getByTestId("pg-snapshot-view");
    await expect(snapshotView).toBeVisible({ timeout: 60_000 });
    await snapshotView.locator("summary").first().click();
    await expect(snapshotView).toContainText("Not run yet in this panel");
    await expect(snapshotView).toContainText("graphic-experiment");
  });
});
