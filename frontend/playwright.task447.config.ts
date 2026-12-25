import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-447 focal config: own vite port (53147) so the shared dev
 * server on :5173 is never reused or disturbed. Video stays OFF —
 * the course regression verifies visual + semantic effects in the
 * DOM/document snapshot, never a recording (AC1/AC2). Gate
 * coverage runs through the domain cohort config instead; this
 * config is the focal/impact-selected lane.
 */
export default defineConfig({
  testDir: "./tests",
  timeout: 300_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  workers: 1,
  use: {
    baseURL: "http://localhost:53147",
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
      command: "npx vite --port 53147 --strictPort",
      url: "http://localhost:53147",
      reuseExistingServer: false,
      timeout: 120_000,
    },
  ],
  projects: [
    {
      name: "task447",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
