import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-586 focal config: own vite port 53586 (never the shared
 * :5173 dev server), mirroring the TASK-581 config shape.
 */
export default defineConfig({
  testDir: "./tests",
  timeout: 900_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  workers: 1,
  use: {
    baseURL: "http://localhost:53586",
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
      command: "npx vite --port 53586 --strictPort",
      url: "http://localhost:53586",
      reuseExistingServer: false,
      timeout: 120_000,
    },
  ],
  projects: [
    {
      name: "task586",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
