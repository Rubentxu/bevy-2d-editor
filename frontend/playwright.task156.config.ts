import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-156 config: dedicated port 53156 (same rationale as the
 * TASK-148 config's 5298: reuseExistingServer on 5173 can silently
 * bind to another worktree's Vite). testMatch lists the TASK-156
 * Open Logic destination spec plus the hierarchy-logic regression
 * specs so they run against this worktree's server via positional
 * file filters.
 */
export default defineConfig({
  testDir: "./tests",
  testMatch: [
    "task156-open-logic-destination.spec.ts",
    "hierarchy-logic-actions.spec.ts",
    "logic-recipe-picker.spec.ts",
    "open-demo-plataformas-gui.spec.ts",
  ],
  timeout: 120_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://localhost:53156",
    headless: true,
    snapshotDir: "tests/baselines",
  },
  webServer: [
    {
      command: "npx vite --port 53156 --strictPort",
      url: "http://localhost:53156",
      reuseExistingServer: false,
      timeout: 60_000,
    },
  ],
  projects: [
    {
      name: "task156",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
