import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-358 config: dedicated port 53158 (same rationale as the
 * TASK-363 config's 53163: reuseExistingServer on 5173 can silently
 * bind to another worktree's Vite). testMatch lists the TASK-358
 * first-visible spec plus the focal creation specs it must not
 * regress (ui-entity-creation, task363 undo-of-creation, task154,
 * task157, task78, task41), all run against this worktree's dev
 * server. Select subsets with `playwright test <file> ...`.
 */
export default defineConfig({
  testDir: "./tests",
  testMatch: [
    "task358-first-visible.spec.ts",
    "ui-entity-creation.spec.ts",
    "task363-undo-selection.spec.ts",
    "task154-inspector-enter.spec.ts",
    "task157-canvas-drag.spec.ts",
    "task78-addcomponent-defaults.spec.ts",
    "task41-canonical-game.spec.ts",
  ],
  timeout: 600_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://localhost:53158",
    headless: true,
    snapshotDir: "tests/baselines",
  },
  webServer: [
    {
      command: "npm run dev -- --port 53158 --strictPort",
      url: "http://localhost:53158",
      reuseExistingServer: false,
      timeout: 180_000,
    },
  ],
  projects: [
    {
      name: "task358",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
