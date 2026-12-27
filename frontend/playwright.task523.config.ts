import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-523 focal config: TWO vite origins on own ports (53123 source,
 * 53124 clean destination) so the shared dev server on :5173 is never
 * reused or disturbed, and the round-trip proves survival across an
 * origin change (separate OPFS), not just a profile change.
 */
export default defineConfig({
  testDir: "./tests",
  timeout: 300_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  workers: 1,
  use: {
    baseURL: "http://localhost:53123",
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
      command: "npx vite --port 53123 --strictPort",
      url: "http://localhost:53123",
      reuseExistingServer: false,
      timeout: 120_000,
    },
    {
      command: "npx vite --port 53124 --strictPort",
      url: "http://localhost:53124",
      reuseExistingServer: false,
      timeout: 120_000,
    },
  ],
  projects: [
    {
      name: "task523",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
