import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-382 config: dedicated port 53182.
 * testMatch lists only the TASK-382 sprite-prune spec.
 */
export default defineConfig({
  testDir: "./tests",
  testMatch: ["task382-sprite-diagnostic-prune.spec.ts"],
  timeout: 600_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://localhost:53182",
    headless: true,
    snapshotDir: "tests/baselines",
  },
  webServer: [
    {
      command: "npm run dev -- --port 53182 --strictPort",
      url: "http://localhost:53182",
      reuseExistingServer: false,
      timeout: 300_000,
    },
  ],
  projects: [
    {
      name: "task382",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
