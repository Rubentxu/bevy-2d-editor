import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-697 focal config: own vite port (53197) so the shared dev
 * server on :5173 is never reused or disturbed. Runs the real-UI
 * discard/save guard journey (TASK-138) and the switch-guard
 * Cancel journey (TASK-444) against the real WASM bridge.
 */
export default defineConfig({
  testDir: "./tests",
  timeout: 300_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  workers: 1,
  use: {
    baseURL: "http://localhost:53197",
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
      command: "npx vite --port 53197 --strictPort",
      url: "http://localhost:53197",
      reuseExistingServer: false,
      timeout: 120_000,
    },
  ],
  projects: [
    {
      name: "task697",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
