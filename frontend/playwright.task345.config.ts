import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-345 config: dedicated port 53145 (same rationale as the
 * TASK-363 config's 53163: reuseExistingServer on 5173 can silently
 * bind to another worktree's Vite). testMatch lists the TASK-345
 * ops-guard spec plus the focal workbench/changeset specs it must not
 * regress: TASK-341 dock badges, cross-resource mid-apply restore,
 * mid-apply restore, and the TASK-84 workbench labels test (run with
 * --grep "workbench expands").
 */
export default defineConfig({
  testDir: "./tests",
  testMatch: [
    "task345-workbench-ops-guard.spec.ts",
    "task341-dock-badges-output.spec.ts",
    "cross-resource-atomicity.spec.ts",
    "mid-apply-restore.spec.ts",
    "task84-residual-visible-errors.spec.ts",
  ],
  timeout: 600_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://localhost:53145",
    headless: true,
    snapshotDir: "tests/baselines",
  },
  webServer: [
    {
      command: "npm run dev -- --port 53145 --strictPort",
      url: "http://localhost:53145",
      reuseExistingServer: false,
      timeout: 180_000,
    },
  ],
  projects: [
    {
      name: "task345",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
