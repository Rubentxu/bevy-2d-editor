import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-269 config: dedicated port 53169 (same rationale as the
 * TASK-168 config's 53168: reuseExistingServer on 5173 can silently
 * bind to another worktree's Vite). testMatch lists only the
 * TASK-269 playground GUI + WebMCP smoke spec, run against this
 * worktree's server.
 */
export default defineConfig({
  testDir: "./tests",
  testMatch: ["task269-playground.spec.ts"],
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
      name: "task269",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
