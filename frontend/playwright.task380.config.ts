import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-380 config: port 53180 (the task's dev port; reuseExistingServer
 * so an already-running `npm run dev -- --port 53180 --strictPort`
 * is reused, otherwise Playwright starts it via webServer below).
 * Runs the TASK-380 spec plus the focal compact-mode and
 * play-preview-banner regressions it touches.
 */
export default defineConfig({
  testDir: "./tests",
  testMatch: [
    "task380-compact-tools-dock.spec.ts",
    "compact-mode.spec.ts",
    "task362-play-preview-banner.spec.ts",
  ],
  timeout: 600_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://localhost:53180",
    headless: true,
    snapshotDir: "tests/baselines",
  },
  webServer: [
    {
      command: "npm run dev -- --port 53180 --strictPort",
      url: "http://localhost:53180",
      reuseExistingServer: true,
      timeout: 180_000,
    },
  ],
  projects: [
    {
      name: "task380",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
