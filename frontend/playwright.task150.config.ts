import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-150 config: dedicated port 53150 (same rationale as the
 * TASK-161 config: reuseExistingServer on 5173 can silently bind to
 * another worktree's Vite). testMatch lists only the TASK-150
 * first-frame spec (AC #2: scene-load spec green).
 */
export default defineConfig({
  testDir: "./tests",
  testMatch: ["task150-first-frame.spec.ts"],
  timeout: 120_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://localhost:53150",
    headless: true,
    snapshotDir: "tests/baselines",
  },
  webServer: [
    {
      command: "npx vite --port 53150 --strictPort",
      url: "http://localhost:53150",
      reuseExistingServer: false,
      timeout: 60_000,
    },
  ],
  projects: [
    {
      name: "task150",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
