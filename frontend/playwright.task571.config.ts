import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-571 focal config: own vite port (53171) so the shared dev
 * server on :5173 is never reused or disturbed.
 */
export default defineConfig({
  testDir: "./tests",
  timeout: 1_500_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  workers: 1,
  use: {
    baseURL: "http://localhost:53171",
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
      command: "npx vite --port 53171 --strictPort",
      url: "http://localhost:53171",
      reuseExistingServer: false,
      timeout: 120_000,
    },
  ],
  projects: [
    {
      name: "task571",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
