import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-363 config: dedicated port 53163 (same rationale as the
 * TASK-269 config's 53169: reuseExistingServer on 5173 can silently
 * bind to another worktree's Vite). testMatch lists the TASK-363
 * undo-selection spec plus the focal TASK-92 menu-undo spec, both
 * run against this worktree's dev server.
 */
export default defineConfig({
  testDir: "./tests",
  testMatch: ["task363-undo-selection.spec.ts", "task92-menu-undo.spec.ts"],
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
      command: "npm run dev -- --port 53163 --strictPort",
      url: "http://localhost:53163",
      reuseExistingServer: false,
      timeout: 180_000,
    },
  ],
  projects: [
    {
      name: "task363",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
