import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-379 config: dedicated port 53179 (53176/53180 are held by
 * sibling workers; 5173 reuse can bind another worktree's Vite).
 * testMatch lists only the TASK-379 Problems-template spec.
 */
export default defineConfig({
  testDir: "./tests",
  testMatch: ["task379-problems-template.spec.ts"],
  timeout: 600_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://localhost:53179",
    headless: true,
    snapshotDir: "tests/baselines",
  },
  webServer: [
    {
      command: "npm run dev -- --port 53179 --strictPort",
      url: "http://localhost:53179",
      reuseExistingServer: false,
      timeout: 300_000,
    },
  ],
  projects: [
    {
      name: "task379",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
