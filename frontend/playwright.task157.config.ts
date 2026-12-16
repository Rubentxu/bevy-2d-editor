import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-157 config: dedicated port 53157 (same rationale as the
 * TASK-138 config's 5299: reuseExistingServer on 5173 can silently
 * bind to another worktree's Vite). testMatch lists only the
 * TASK-157 canvas drag journey so it runs against this worktree's
 * server via positional file filters.
 */
export default defineConfig({
  testDir: "./tests",
  testMatch: ["task157-canvas-drag.spec.ts"],
  timeout: 180_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://localhost:53157",
    headless: true,
    snapshotDir: "tests/baselines",
  },
  webServer: [
    {
      command: "npx vite --port 53157 --strictPort",
      url: "http://localhost:53157",
      reuseExistingServer: false,
      timeout: 60_000,
    },
  ],
  projects: [
    {
      name: "task157",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
