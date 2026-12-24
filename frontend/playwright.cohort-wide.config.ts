import { defineConfig, devices } from "@playwright/test";

/**
 * Wide-viewport task cohort (TASK-297, audit 2026-12 H8).
 *
 * Consolidates the former per-task configs task57/58/59/60/63/65/66/67/68/
 * 69/70/71/73/74/75/76/78/79/80/81/82/83/84/85/86/87/89/91/94, which were
 * identical except for testMatch, timeout, and their dedicated port.
 * Preserved per-group semantics: viewport 1600x1000 with
 * deviceScaleFactor 1 (the pin these specs were written against),
 * expect timeout 60_000, fullyParallel false. Test timeout is the
 * 600_000 maximum of the source configs.
 *
 * Server: the shared cohort server (Vite dev on 5173,
 * reuseExistingServer, plus the mock AI proxy), same as
 * playwright.domain/full.config.ts. The per-task dedicated ports
 * existed so concurrent worktrees would not collide on 5173 during
 * interactive dev loops; the PipelineK full gate runs sequentially
 * in a single workspace, where 5173 is this tree's own Vite (the
 * wasm-pack plugin rebuilds the glue from this tree on start).
 */
export default defineConfig({
  testDir: "./tests",
  testMatch: [
    "task57-sprite-image.spec.ts",
    "task58-sprite-material.spec.ts",
    "task59-animation-clips.spec.ts",
    "task60-animation-logic.spec.ts",
    "task63-texture-profiles.spec.ts",
    "task65-png-route.spec.ts",
    "task66-clip-markers.spec.ts",
    "task67-logic-node-fields.spec.ts",
    "task68-sprite-diagnostics.spec.ts",
    "task69-asset-navigator.spec.ts",
    "task70-visible-failure-feedback.spec.ts",
    "task71-export-dialog.spec.ts",
    "task73-direct-logic-binding.spec.ts",
    "task74-logic-roundtrip.spec.ts",
    "task75-tilesets.spec.ts",
    "task76-export-code.spec.ts",
    "task78-addcomponent-defaults.spec.ts",
    "task79-instance-overrides.spec.ts",
    "task80-auto-layer-search.spec.ts",
    "task81-logic-delete-disconnect.spec.ts",
    "task82-clip-lifecycle.spec.ts",
    "task83-world-workspace.spec.ts",
    "task84-residual-visible-errors.spec.ts",
    "task85-corrupt-png-import.spec.ts",
    "task86-apply-back-removed.spec.ts",
    "task87-first-contact.spec.ts",
    "task89-honest-ui.spec.ts",
    "task91-menu-honesty.spec.ts",
    "task94-clip-rename.spec.ts",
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
        viewport: { width: 1600, height: 1000 },
      },
    },
  ],
});
