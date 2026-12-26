import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-459 focal GUI witness config: own vite port (53159) so the
 * shared dev server on :5173 is never reused or disturbed.
 */
export default defineConfig({
  testDir: "./tests",
  testMatch: "task459-logic-capability.spec.ts",
  timeout: 300_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  workers: 1,
  use: {
    baseURL: "http://localhost:53159",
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
      command: "npx vite --port 53159 --strictPort",
      url: "http://localhost:53159",
      reuseExistingServer: false,
      timeout: 120_000,
    },
  ],
  projects: [
    {
      name: "task459",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
