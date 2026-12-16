import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-155 config: dedicated port 53155 (same rationale as the
 * TASK-138 config's 5299: reuseExistingServer on 5173 can silently
 * bind to another worktree's Vite). testMatch lists only the
 * TASK-155 batch-import spec, run against this worktree's server.
 */
export default defineConfig({
  testDir: "./tests",
  testMatch: ["task155-batch-import.spec.ts"],
  timeout: 120_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://localhost:53155",
    headless: true,
    snapshotDir: "tests/baselines",
  },
  webServer: [
    {
      command: "npx vite --port 53155 --strictPort",
      url: "http://localhost:53155",
      reuseExistingServer: false,
      timeout: 60_000,
    },
  ],
  projects: [
    {
      name: "task155",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
