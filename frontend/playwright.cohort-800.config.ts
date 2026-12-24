import { defineConfig, devices } from "@playwright/test";

/**
 * 1280x800 task cohort (TASK-297, audit 2026-12 H8).
 *
 * Consolidates the former per-task configs task88/92/93/95/96/97/98 and
 * task114/116/117, identical except for testMatch, timeout, and their
 * dedicated port. Preserved per-group semantics: viewport 1280x800
 * with deviceScaleFactor 1 (density/layout defects are measured at
 * this size), expect timeout 60_000, fullyParallel false. Test
 * timeout is the 600_000 maximum of the source configs.
 *
 * Server: the shared cohort server (Vite dev on 5173,
 * reuseExistingServer, plus the mock AI proxy), same as
 * playwright.domain/full.config.ts. The per-task dedicated ports
 * existed so concurrent worktrees would not collide on 5173 during
 * interactive dev loops; the PipelineK full gate runs sequentially
 * in a single workspace, where 5173 is this tree's own Vite (the
 * wasm-pack plugin rebuilds the glue from this tree on start). The
 * former TASK114/116/117_WEB_CMD env overrides (dev-loop server
 * swaps) have no gate equivalent and are dropped with the configs.
 */
export default defineConfig({
  testDir: "./tests",
  testMatch: [
    "task114-escape-focus.spec.ts",
    "task116-tile-canvas.spec.ts",
    "task117-autointgrid-layers.spec.ts",
    "task88-panel-density.spec.ts",
    "task92-menu-undo.spec.ts",
    "task93-menubar-honesty.spec.ts",
    "task95-command-palette.spec.ts",
    "task96-tiles-gui.spec.ts",
    "task97-focus-after-create.spec.ts",
    "task98-layers-tile-row.spec.ts",
  ],
  timeout: 600_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://localhost:5173",
    headless: true,
    snapshotDir: "tests/baselines",
  },
  webServer: [
    {
      command: "node tests/fixtures/mock-ai-proxy.mjs",
      url: "http://localhost:11436/health",
      reuseExistingServer: true,
      timeout: 10_000,
      stdout: "ignore",
      stderr: "pipe",
    },
    {
      command: "npx vite",
      url: "http://localhost:5173",
      reuseExistingServer: true,
      timeout: 60_000,
    },
  ],
  projects: [
    {
      name: "chromium",
      use: {
        ...devices["Desktop Chrome"],
        deviceScaleFactor: 1,
        viewport: { width: 1280, height: 800 },
      },
    },
  ],
});
