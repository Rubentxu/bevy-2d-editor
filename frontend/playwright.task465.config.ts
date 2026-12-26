import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-465 config: own vite port (53165) so the shared dev server
 * on :5173 is never reused or disturbed. Serves both the harness
 * spec (tests/task465-harness.html, no WASM) and the real-app spec
 * against the same dev build. Video stays off.
 */
export default defineConfig({
  testDir: "./tests",
  timeout: 300_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  workers: 1,
  use: {
    baseURL: "http://localhost:53165",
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
      command: "npx vite --port 53165 --strictPort",
      url: "http://localhost:53165",
      reuseExistingServer: false,
      timeout: 120_000,
    },
  ],
  projects: [
    {
      name: "task465",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
