import { test, expect, type Page } from "@playwright/test";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { openMenu } from "./helpers/canonical-ui";

/**
 * task790-studio-cost (TASK-790) — attribute the cost of a studio
 * change and detect residual work.
 *
 * AC1: the runtime-preview Diagnóstico table shows only observable
 * metrics, each with unit, interval and origin; initial studio load
 * is separated from hot swap, and GPU time is explicitly not
 * measured (no figure without a measurement).
 * AC2: 30 studio alternations on this machine/scene produce p50/p95
 * for opening (in-app recorder + external click→visible timing),
 * typed-lane bridge calls per open, response sizes and slow frames;
 * the agent-readable JSON artifact is written to
 * docs/testing/task790-studio-cost.json (baseline revision compared
 * when TASK790_BASELINE_JSON points at the base-revision lane).
 * AC3: after the studio closes, residual studio work reads 0; while
 * the studio covers the scene the hidden inspector sampling pauses.
 *
 * Seeding drives the bridge test seam (setup only); every studio
 * open/close is the real user path (Tools menu → Atlas, Volver).
 *
 * Config: playwright.task790.config.ts (port 53790).
 */

const WASM_LOAD_TIMEOUT = 120_000;
const ALTERNATIONS = 30;
const HERE = dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = resolve(HERE, "..", "..");
const ARTIFACT_PATH = join(REPO_ROOT, "docs", "testing", "task790-studio-cost.json");

const HERO_SCENE = {
  version: "0.1",
  scene_id: "task790-studio-cost",
  name: "Task790 Studio Cost",
  entities: [
    {
      id: "hero790",
      name: "Hero790",
      components: [
        { type_id: "editor.Name", values: { name: "Hero790" } },
        {
          type_id: "editor.Transform2D",
          values: {
            translation: { x: 0, y: 0 },
            rotation: 0,
            scale: { x: 1, y: 1 },
          },
        },
        { type_id: "editor.Sprite2D", values: {} },
      ],
    },
  ],
};

function percentile(values: readonly number[], p: number): number {
  if (values.length === 0) return 0;
  const sorted = [...values].sort((a, b) => a - b);
  const rank = Math.min(
    sorted.length,
    Math.max(1, Math.ceil((p / 100) * sorted.length)),
  );
  return sorted[rank - 1] as number;
}

function summarize(values: readonly number[]) {
  return {
    n: values.length,
    min: values.length ? Math.min(...values) : 0,
    p50: percentile(values, 50),
    p95: percentile(values, 95),
    max: values.length ? Math.max(...values) : 0,
  };
}

async function boot(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.evaluate(() => {
    document.querySelector('[data-testid="welcome-overlay"]')?.remove();
  });
  await page.waitForFunction(
    () =>
      typeof (window as any).__editorTest__?.load_scene_json === "function" &&
      typeof (window as any).__editorTest__?.dispatch_command === "function",
    undefined,
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.evaluate((scene) => {
    (window as any).__editorTest__.load_scene_json(JSON.stringify(scene));
  }, HERO_SCENE);
  await expect(
    page.locator('[data-testid="hierarchy-entity-hero790"]'),
  ).toBeVisible({ timeout: 30_000 });
  await page.waitForTimeout(1500);
}

async function openAtlas(page: Page): Promise<void> {
  const toolsMenu = await openMenu(page, "tools");
  await toolsMenu.locator('[data-testid="menu-item-atlas-studio"]').click();
  await expect(page.locator('[data-testid="studio-window"]')).toHaveAttribute(
    "data-studio",
    "atlas",
    { timeout: 30_000 },
  );
}

async function closeStudio(page: Page): Promise<void> {
  await page.locator('[data-testid="studio-back"]').click();
  await expect(page.locator('[data-testid="studio-window"]')).toHaveCount(0, {
    timeout: 30_000,
  });
}

test("TASK-790 studio cost attribution, 30 alternations, zero residual", async ({
  page,
}) => {
  test.setTimeout(600_000);
  const pageErrors: string[] = [];
  page.on("pageerror", (e) => pageErrors.push(String(e)));

  await boot(page);

  // The inspector section sits below the fold of its scrollable
  // panel: bring it into view so hidden-view sampling is active
  // (TASK-790 pauses the sampler while the section is off-screen).
  await page
    .locator('[data-testid="rpi-diagnostics"]')
    .scrollIntoViewIfNeeded({ timeout: 30_000 });
  await expect(
    page.locator('[data-testid="rpi-diag-sampling-state"]'),
  ).toContainText("active", { timeout: 30_000 });

  // AC1: Diagnóstico surface with unit/interval/origin columns.
  const diag = page.locator('[data-testid="rpi-diagnostics"]');
  await expect(diag).toBeVisible({ timeout: 30_000 });
  await expect(diag).toContainText("Unit");
  await expect(diag).toContainText("Interval");
  await expect(diag).toContainText("Origin");
  await expect(page.locator('[data-testid="rpi-diag-gpu-note"]')).toContainText(
    "not measured",
  );

  // AC2: 30 alternations (real menu open / Volver close each time).
  const externalOpenMs: number[] = [];
  for (let i = 0; i < ALTERNATIONS; i += 1) {
    const t0 = Date.now();
    await openAtlas(page);
    externalOpenMs.push(Date.now() - t0);
    await closeStudio(page);
  }
  expect(externalOpenMs).toHaveLength(ALTERNATIONS);

  await page
    .locator('[data-testid="rpi-diagnostics"]')
    .scrollIntoViewIfNeeded({ timeout: 30_000 });

  // Recorder aggregates land on the next visible refresh (1 s poll):
  // 1 initial + 29 hot opens, bridge calls recorded for all 30.
  await expect(page.locator('[data-testid="rpi-diag-initial-open"]')).toContainText(
    "n=1",
    { timeout: 30_000 },
  );
  await expect(page.locator('[data-testid="rpi-diag-hot-open"]')).toContainText(
    "n=29",
    { timeout: 30_000 },
  );
  await expect(
    page.locator('[data-testid="rpi-diag-bridge-per-open"]'),
  ).toContainText("n=30", { timeout: 30_000 });
  await expect(
    page.locator('[data-testid="rpi-diag-response-bytes"]'),
  ).toContainText("bytes", { timeout: 30_000 });
  await expect(page.locator('[data-testid="rpi-diag-slow-frames"]')).toContainText(
    "/",
    { timeout: 30_000 },
  );

  // Snapshot the AC2 aggregates now: the AC3 hidden-view check below
  // opens the studio once more, which must not inflate the
  // 30-alternation counts recorded in the artifact.
  const readDiag = async (testid: string) =>
    (await page.locator(`[data-testid="${testid}"]`).textContent())?.trim() ?? "";
  const alternationDiag = {
    initialOpen: await readDiag("rpi-diag-initial-open"),
    hotOpen: await readDiag("rpi-diag-hot-open"),
    bridgeCallsPerOpen: await readDiag("rpi-diag-bridge-per-open"),
    bridgeCallsSession: await readDiag("rpi-diag-bridge-calls"),
    responseBytes: await readDiag("rpi-diag-response-bytes"),
    slowFrames: await readDiag("rpi-diag-slow-frames"),
  };

  // AC3: after close, no studio session remains; sampling resumes.
  await expect(page.locator('[data-testid="rpi-diag-residual"]')).toHaveText("0", {
    timeout: 30_000,
  });
  await expect(
    page.locator('[data-testid="rpi-diag-sampling-state"]'),
  ).toContainText("active", { timeout: 30_000 });

  // AC3 hidden view: while the studio covers the scene, the hidden
  // inspector reports its sampling paused (no bridge polling from
  // the covered shell).
  await openAtlas(page);
  await expect(
    page.locator('[data-testid="rpi-diag-sampling-state"]'),
  ).toContainText("paused", { timeout: 30_000 });
  await closeStudio(page);
  await expect(
    page.locator('[data-testid="rpi-diag-sampling-state"]'),
  ).toContainText("active", { timeout: 30_000 });
  await expect(page.locator('[data-testid="rpi-diag-residual"]')).toHaveText("0", {
    timeout: 30_000,
  });

  expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);

  // Agent-readable measurement artifact (AC2). Baseline lane is
  // merged when TASK790_BASELINE_JSON points at a base-revision
  // measurement; otherwise the baseline field records that honestly.
  const baselinePath = process.env.TASK790_BASELINE_JSON;
  const baseline =
    baselinePath && existsSync(baselinePath)
      ? (JSON.parse(readFileSync(baselinePath, "utf8")) as Record<string, unknown>)
      : null;
  const read = async (testid: string) =>
    (await page.locator(`[data-testid="${testid}"]`).textContent())?.trim() ?? "";
  const artifact = {
    hostLoadNote:
      "host load during measurement is recorded by the operator in the task evidence; external (Playwright) timings include driver round-trips and host contention, the in-app recorder lane (mount to first frame) is the phase metric",
    task: "TASK-790",
    candidateRevision: process.env.TASK790_REVISION ?? "working-tree",
    baselineRevision: "f8c3866",
    scene: "task790-studio-cost (hero790)",
    alternations: ALTERNATIONS,
    measuredAt: new Date().toISOString(),
    machine: "same machine for baseline and candidate lanes",
    candidate: {
      openMsExternal: {
        initial: summarize(externalOpenMs.slice(0, 1)),
        hot: summarize(externalOpenMs.slice(1)),
        all: summarize(externalOpenMs),
      },
      initialOpenDiag: alternationDiag.initialOpen,
      hotOpenDiag: alternationDiag.hotOpen,
      bridgeCallsPerOpenDiag: alternationDiag.bridgeCallsPerOpen,
      bridgeCallsSessionDiag: alternationDiag.bridgeCallsSession,
      responseBytesDiag: alternationDiag.responseBytes,
      slowFramesDiag: alternationDiag.slowFrames,
      residualAfterClose: Number(await read("rpi-diag-residual")),
      samplingStateAfterClose: await read("rpi-diag-sampling-state"),
      gpuTimeMs: null,
      gpuTimeNote:
        "not measured: no GPU timing is claimed anywhere (TASK-790 AC3)",
    },
    baseline: baseline ?? {
      note: "NOT_MEASURED in this run: set TASK790_BASELINE_JSON to the base-revision lane artifact to compare",
    },
  };
  writeFileSync(ARTIFACT_PATH, JSON.stringify(artifact, null, 2) + "\n");
  expect(artifact.candidate.residualAfterClose).toBe(0);
  expect(artifact.candidate.openMsExternal.all.n).toBe(ALTERNATIONS);
});
