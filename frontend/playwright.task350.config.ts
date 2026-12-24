import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-350 config: dedicated port 53150 (same rationale as the
 * TASK-363 config's 53163: reuseExistingServer on 5173 can silently
 * bind to another worktree's Vite). testMatch lists the TASK-350
 * disabled-reason spec, run against this worktree's dev server.
 */
export default defineConfig({
  testDir: "./tests",
  testMatch: ["task350-disabled-reasons.spec.ts"],
  timeout: 600_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://localhost:53150",
    headless: true,
    snapshotDir: "tests/baselines",
  },
  webServer: [
    {
      command: "npm run dev -- --port 53150 --strictPort",
      url: "http://localhost:53150",
      reuseExistingServer: false,
      timeout: 180_000,
    },
  ],
  projects: [
    {
      name: "task350",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
