import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-161 config: dedicated port 53161 (same rationale as the
 * TASK-138 config's 5299: reuseExistingServer on 5173 can silently
 * bind to another worktree's Vite). testMatch lists only the
 * TASK-161 positional-sensor spec.
 */
export default defineConfig({
  testDir: "./tests",
  testMatch: ["task161-positional-sensors.spec.ts"],
  timeout: 120_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://localhost:53161",
    headless: true,
    snapshotDir: "tests/baselines",
  },
  webServer: [
    {
      command: "npx vite --port 53161 --strictPort",
      url: "http://localhost:53161",
      reuseExistingServer: false,
      timeout: 60_000,
    },
  ],
  projects: [
    {
      name: "task161",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
