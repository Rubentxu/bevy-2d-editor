import { defineConfig, devices } from "@playwright/test";

/**
 * Default-viewport task cohort (TASK-297, audit 2026-12 H8).
 *
 * Consolidates the former per-task configs task44/53/72/155/157/163/
 * 165/167/168 (single untagged specs on the default Desktop Chrome
 * viewport — task72's explicit 1280x720 is that device's default) and
 * the multi-spec union configs task28/138/148/156, whose exact
 * testMatch unions (task spec plus its regression specs) are preserved
 * here verbatim so gate execution is unchanged. No grep: most of
 * these specs carry no cohort tag, so they cannot run under the
 * tag-filtered domain/full configs without editing the specs.
 * Preserved semantics: expect timeout 60_000, fullyParallel false.
 * Test timeout is the 600_000 maximum of the source configs.
 *
 * Server: the shared cohort server (Vite dev on 5173,
 * reuseExistingServer, plus the mock AI proxy), same as
 * playwright.domain/full.config.ts. The per-task dedicated ports
 * (and task44's TASK44_WEB_CMD dev-loop override) existed so
 * concurrent worktrees would not collide on 5173 during interactive
 * dev loops; the PipelineK full gate runs sequentially in a single
 * workspace, where 5173 is this tree's own Vite.
 */
export default defineConfig({
  testDir: "./tests",
  testMatch: [
    "task44-revision-events.spec.ts",
    "task53-scene-refresh.spec.ts",
    "task72-export-render.spec.ts",
    "task155-batch-import.spec.ts",
    "task157-canvas-drag.spec.ts",
    "task163-translate-trigger.spec.ts",
    "task165-drag-translate-trigger.spec.ts",
    "task167-space-pan.spec.ts",
    "task168-persisted-edge-visible.spec.ts",
    "mode-context-bar.spec.ts",
    "multi-scene.spec.ts",
    "task138-unsaved-guard.spec.ts",
    "task26-scene-rename.spec.ts",
    "task27-document-navigation.spec.ts",
    "task28-document-navigation.spec.ts",
    "task38-opfs-interruption.spec.ts",
    "load-sample-real-loader.spec.ts",
    "onboarding-no-duplicate.spec.ts",
    "open-demo-plataformas-gui.spec.ts",
    "tutorial-walkthrough.spec.ts",
    "ux-onboarding.spec.ts",
    "ux-welcome.spec.ts",
    "hierarchy-logic-actions.spec.ts",
    "logic-recipe-picker.spec.ts",
    "task156-open-logic-destination.spec.ts",
    "app-characterization.spec.ts",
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
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
