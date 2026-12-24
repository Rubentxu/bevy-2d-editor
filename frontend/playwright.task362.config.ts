import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-362 config: dedicated port 53162 (same rationale as the
 * TASK-363 config's 53163: reuseExistingServer on 5173 can silently
 * bind to another worktree's Vite; ports 53157/53158/53161 belong to
 * concurrent sessions). testMatch lists only the TASK-362
 * play-preview-banner spec, run against this worktree's dev server.
 */
export default defineConfig({
  testDir: "./tests",
  testMatch: ["task362-play-preview-banner.spec.ts"],
  timeout: 600_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://localhost:53162",
    headless: true,
    snapshotDir: "tests/baselines",
  },
  webServer: [
    {
      command: "npm run dev -- --port 53162 --strictPort",
      url: "http://localhost:53162",
      reuseExistingServer: false,
      timeout: 180_000,
    },
  ],
  projects: [
    {
      name: "task362",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
