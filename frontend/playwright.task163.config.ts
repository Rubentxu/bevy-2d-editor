import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-163 config: dedicated port 53163 (same rationale as the
 * TASK-138 config's 5299: reuseExistingServer on 5173 can silently
 * bind to another worktree's Vite). testMatch lists only the
 * TASK-163 spec, run against this worktree's server.
 */
export default defineConfig({
  testDir: "./tests",
  testMatch: ["task163-translate-trigger.spec.ts"],
  timeout: 600_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://localhost:53163",
    headless: true,
    snapshotDir: "tests/baselines",
  },
  webServer: [
    {
      command: "npx vite --port 53163 --strictPort",
      url: "http://localhost:53163",
      reuseExistingServer: false,
      timeout: 180_000,
    },
  ],
  projects: [
    {
      name: "task163",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
