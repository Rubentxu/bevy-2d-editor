import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-510 focal config: own vite port (53110) so the shared dev
 * server on :5173 is never reused or disturbed. Gate coverage of
 * this spec runs through the domain cohort config (the spec is
 * tagged @domain); this config is the focal lane.
 */
export default defineConfig({
  testDir: "./tests",
  timeout: 300_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  workers: 1,
  use: {
    baseURL: "http://localhost:53110",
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
      command: "npx vite --port 53110 --strictPort",
      url: "http://localhost:53110",
      reuseExistingServer: false,
      timeout: 120_000,
    },
  ],
  projects: [
    {
      name: "task510",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
