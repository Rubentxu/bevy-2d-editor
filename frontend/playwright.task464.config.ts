import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-464 focal probe config: own vite port (53164) so the shared
 * dev server on :5173 is never reused or disturbed.
 */
export default defineConfig({
  testDir: "./tests",
  timeout: 300_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  workers: 1,
  use: {
    baseURL: "http://localhost:53164",
    headless: true,
    video: "off",
    snapshotDir: "tests/baselines",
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
      command: "npx vite --port 53164 --strictPort",
      url: "http://localhost:53164",
      reuseExistingServer: false,
      timeout: 120_000,
    },
  ],
  projects: [
    {
      name: "task464",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
