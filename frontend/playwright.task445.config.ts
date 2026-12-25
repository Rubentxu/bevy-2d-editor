import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-445 focal probe config: own vite port (53145) so the shared
 * dev server on :5173 is never reused or disturbed. Video stays
 * off — the probe verifies semantic results in the document
 * snapshot and live-region/toast text, never a recording (AC1).
 */
export default defineConfig({
  testDir: "./tests",
  timeout: 300_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  workers: 1,
  use: {
    baseURL: "http://localhost:53145",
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
      command: "npx vite --port 53145 --strictPort",
      url: "http://localhost:53145",
      reuseExistingServer: false,
      timeout: 120_000,
    },
  ],
  projects: [
    {
      name: "task445",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
