import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-589 focal config: own vite port (53589) so the shared dev
 * server on :5173 is never reused or disturbed (TASK-561 pattern).
 */
export default defineConfig({
  testDir: "./tests",
  timeout: 1_500_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  workers: 1,
  use: {
    baseURL: "http://localhost:53589",
    headless: true,
    snapshotDir: "tests/baselines",
    video: "off",
  },
  webServer: [
    {
      command: "node tests/fixtures/mock-ai-proxy.mjs",
      url: "http://localhost:11436/health",
      reuseExistingServer: true,
      timeout: 10_000,
      stdout: "ignore",
      stderr: "pipe",
    },
    {
      command: "npx vite --port 53589 --strictPort",
      url: "http://localhost:53589",
      reuseExistingServer: false,
      timeout: 120_000,
    },
  ],
  projects: [
    {
      name: "task589",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
