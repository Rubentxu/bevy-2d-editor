import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-581 focal config: TWO vite origins on own ports (53181
 * source, 53182 second origin) so the shared dev server on :5173
 * is never reused or disturbed, and the port-change lane proves
 * OPFS does not follow across origins. Mirrors the TASK-523
 * config shape.
 */
export default defineConfig({
  testDir: "./tests",
  timeout: 300_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  workers: 1,
  use: {
    baseURL: "http://localhost:53181",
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
      command: "npx vite --port 53181 --strictPort",
      url: "http://localhost:53181",
      reuseExistingServer: false,
      timeout: 120_000,
    },
    {
      command: "npx vite --port 53182 --strictPort",
      url: "http://localhost:53182",
      reuseExistingServer: false,
      timeout: 120_000,
    },
  ],
  projects: [
    {
      name: "task581",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
