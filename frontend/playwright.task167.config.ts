import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-167 config: dedicated port 53167 (same rationale as the
 * TASK-157 config's 53157: reuseExistingServer on 5173 can silently
 * bind to another worktree's Vite). testMatch lists only the
 * TASK-167 Space-pan journey so it runs against this worktree's
 * server via positional file filters.
 */
export default defineConfig({
  testDir: "./tests",
  testMatch: ["task167-space-pan.spec.ts"],
  timeout: 180_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://localhost:53167",
    headless: true,
    snapshotDir: "tests/baselines",
  },
  webServer: [
    {
      command: "npx vite --port 53167 --strictPort",
      url: "http://localhost:53167",
      reuseExistingServer: false,
      timeout: 60_000,
    },
  ],
  projects: [
    {
      name: "task167",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
