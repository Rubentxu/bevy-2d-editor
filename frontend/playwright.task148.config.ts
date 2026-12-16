import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-148 config: dedicated port 5298 (same rationale as the
 * TASK-138 config's 5299: reuseExistingServer on 5173 can silently
 * bind to another worktree's Vite). testMatch lists the TASK-148
 * GUI-open spec plus the welcome/onboarding/sample regression specs
 * so they run against this worktree's server.
 */
export default defineConfig({
  testDir: "./tests",
  testMatch: [
    "open-demo-plataformas-gui.spec.ts",
    "load-sample-real-loader.spec.ts",
    "tutorial-walkthrough.spec.ts",
    "onboarding-no-duplicate.spec.ts",
    "ux-welcome.spec.ts",
    "ux-onboarding.spec.ts",
  ],
  timeout: 120_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://localhost:5298",
    headless: true,
    snapshotDir: "tests/baselines",
  },
  webServer: [
    {
      command: "npx vite --port 5298 --strictPort",
      url: "http://localhost:5298",
      reuseExistingServer: false,
      timeout: 60_000,
    },
  ],
  projects: [
    {
      name: "task148",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
