import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-343 config: dedicated port 53143 (TASK-341 uses 53141,
 * TASK-364 uses 53164; reuseExistingServer on 5173 can silently bind
 * to another worktree's Vite). testMatch lists the TASK-343 spec plus
 * the focal existing Problems/ValidationCenter specs, all run against
 * this worktree's dev server.
 */
export default defineConfig({
  testDir: "./tests",
  testMatch: [
    "task343-problems-validation-link.spec.ts",
    "validation-center-inbox.spec.ts",
    "task68-sprite-diagnostics.spec.ts",
    "task84-residual-visible-errors.spec.ts",
    "window-surface-fitness.spec.ts",
  ],
  timeout: 600_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://localhost:53143",
    headless: true,
    snapshotDir: "tests/baselines",
  },
  webServer: [
    {
      command: "npm run dev -- --port 53143 --strictPort",
      url: "http://localhost:53143",
      reuseExistingServer: false,
      timeout: 180_000,
    },
  ],
  projects: [
    {
      name: "task343",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
