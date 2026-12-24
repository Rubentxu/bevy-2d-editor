import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-364 config: dedicated port 53164 (same rationale as the
 * TASK-363 config's 53163: reuseExistingServer on 5173 can silently
 * bind to another worktree's Vite). testMatch lists the TASK-364
 * focus-order spec plus the focal keyboard/dock specs it must not
 * regress (task114 escape-focus, task97 focus-after-create, ux-dock),
 * all run against this worktree's dev server.
 */
export default defineConfig({
  testDir: "./tests",
  testMatch: [
    "task364-focus-order.spec.ts",
    "task114-escape-focus.spec.ts",
    "task97-focus-after-create.spec.ts",
    "ux-dock.spec.ts",
  ],
  timeout: 600_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://localhost:53164",
    headless: true,
    snapshotDir: "tests/baselines",
  },
  webServer: [
    {
      command: "npm run dev -- --port 53164 --strictPort",
      url: "http://localhost:53164",
      reuseExistingServer: false,
      timeout: 180_000,
    },
  ],
  projects: [
    {
      name: "task364",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
