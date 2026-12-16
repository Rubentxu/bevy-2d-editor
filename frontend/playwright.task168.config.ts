import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-168 config: dedicated port 53168 (same rationale as the
 * TASK-165 config's 53165: reuseExistingServer on 5173 can silently
 * bind to another worktree's Vite). testMatch lists only the
 * TASK-168 persisted-edge visibility spec, run against this
 * worktree's server.
 */
export default defineConfig({
  testDir: "./tests",
  testMatch: ["task168-persisted-edge-visible.spec.ts"],
  timeout: 600_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://localhost:53168",
    headless: true,
    snapshotDir: "tests/baselines",
  },
  webServer: [
    {
      command: "npx vite --port 53168 --strictPort",
      url: "http://localhost:53168",
      reuseExistingServer: false,
      timeout: 180_000,
    },
  ],
  projects: [
    {
      name: "task168",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
