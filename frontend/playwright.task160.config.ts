import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-160 config: dedicated port 53160 (same rationale as the
 * TASK-151 config's 5199: reuseExistingServer on 5173 can silently
 * bind to another worktree's Vite). testMatch lists only the
 * TASK-160 world-dirty reload-warn journey; run via positional
 * filter under
 * `bld e2e npx playwright test --config=playwright.task160.config.ts`.
 */
export default defineConfig({
  testDir: "./tests",
  testMatch: ["task160-world-dirty-reload.spec.ts"],
  timeout: 120_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://localhost:53160",
    headless: true,
    snapshotDir: "tests/baselines",
  },
  webServer: [
    {
      command: "npx vite --port 53160 --strictPort",
      url: "http://localhost:53160",
      reuseExistingServer: false,
      timeout: 60_000,
    },
  ],
  projects: [
    {
      name: "task160",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
