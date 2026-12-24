import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-369 config: dedicated port 53169 (same rationale as the
 * TASK-269 config: reuseExistingServer on 5173 can silently bind
 * to another worktree's Vite). testMatch lists only the TASK-369
 * replay-bridge browser spec, run against this worktree's server.
 */
export default defineConfig({
  testDir: "./tests",
  testMatch: ["task369-playground-replay.spec.ts"],
  timeout: 600_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://localhost:53169",
    headless: true,
    snapshotDir: "tests/baselines",
  },
  webServer: [
    {
      command: "npx vite --port 53169 --strictPort",
      url: "http://localhost:53169",
      reuseExistingServer: false,
      timeout: 180_000,
    },
  ],
  projects: [
    {
      name: "task369",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
