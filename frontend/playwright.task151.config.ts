import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-151 config: dedicated port 5199 (same rationale as the
 * TASK-138 config's 5299: reuseExistingServer on 5173 can silently
 * bind to another worktree's Vite). testMatch lists only the
 * TASK-151 reload-warn journey; run via positional filter under
 * `bld e2e npx playwright test --config=playwright.task151.config.ts`.
 */
export default defineConfig({
  testDir: "./tests",
  testMatch: ["task151-reload-warn.spec.ts"],
  timeout: 120_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://localhost:5199",
    headless: true,
    snapshotDir: "tests/baselines",
  },
  webServer: [
    {
      command: "npx vite --port 5199 --strictPort",
      url: "http://localhost:5199",
      reuseExistingServer: false,
      timeout: 60_000,
    },
  ],
  projects: [
    {
      name: "task151",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
