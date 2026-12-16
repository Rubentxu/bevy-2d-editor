import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-165 config: dedicated port 53165 (same rationale as the
 * TASK-163 config's 53163: reuseExistingServer on 5173 can silently
 * bind to another worktree's Vite). testMatch lists only the
 * TASK-165 fresh drag spec, run against this worktree's server.
 */
export default defineConfig({
  testDir: "./tests",
  testMatch: ["task165-drag-translate-trigger.spec.ts"],
  timeout: 600_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://localhost:53165",
    headless: true,
    snapshotDir: "tests/baselines",
  },
  webServer: [
    {
      command: "npx vite --port 53165 --strictPort",
      url: "http://localhost:53165",
      reuseExistingServer: false,
      timeout: 180_000,
    },
  ],
  projects: [
    {
      name: "task165",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
