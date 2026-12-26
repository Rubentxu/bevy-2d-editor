import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-486 focal config: own vite port (53186) so the shared dev
 * server on :5173 is never reused or disturbed.
 */
export default defineConfig({
  testDir: "./tests",
  testMatch: "task486-duplicate-cardinality.spec.ts",
  timeout: 300_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  workers: 1,
  use: {
    baseURL: "http://localhost:53186",
    headless: true,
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
      command: "npx vite --port 53186 --strictPort",
      url: "http://localhost:53186",
      reuseExistingServer: false,
      timeout: 120_000,
    },
  ],
  projects: [
    {
      name: "task486",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
