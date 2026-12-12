import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-28 config: dedicated port 5175 (same rationale as the
 * TASK-27 config's 5174: the shared domain config's
 * reuseExistingServer on 5173 can silently bind to another
 * worktree's Vite). testMatch also lists the two named regression
 * specs (multi-scene, mode-context-bar) so they can run against
 * this worktree's server via positional file filters.
 */
export default defineConfig({
  testDir: "./tests",
  testMatch: [
    "app-characterization.spec.ts",
    "task28-document-navigation.spec.ts",
    "multi-scene.spec.ts",
    "mode-context-bar.spec.ts",
  ],
  timeout: 120_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://localhost:5175",
    headless: true,
    snapshotDir: "tests/baselines",
  },
  webServer: [
    {
      command: "npx vite --port 5175 --strictPort",
      url: "http://localhost:5175",
      reuseExistingServer: false,
      timeout: 60_000,
    },
  ],
  projects: [
    {
      name: "task28",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
