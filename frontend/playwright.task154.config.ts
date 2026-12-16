import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-154 config: dedicated port 53154 (same rationale as the
 * TASK-138 config's 5299: reuseExistingServer on 5173 can silently
 * bind to another worktree's Vite). testMatch lists only the
 * TASK-154 inspector-Enter journey, run against this worktree's
 * server.
 */
export default defineConfig({
  testDir: "./tests",
  testMatch: ["task154-inspector-enter.spec.ts"],
  timeout: 180_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://localhost:53154",
    headless: true,
    snapshotDir: "tests/baselines",
  },
  webServer: [
    {
      command: "npx vite --port 53154 --strictPort",
      url: "http://localhost:53154",
      reuseExistingServer: false,
      timeout: 60_000,
    },
  ],
  projects: [
    {
      name: "task154",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
