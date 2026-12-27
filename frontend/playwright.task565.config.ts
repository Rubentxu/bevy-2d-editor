import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-565 focal config: TWO vite origins on own ports (53175 source,
 * 53177 clean destination) so the shared dev server on :5173 is never
 * reused or disturbed, and the LUMI restore proves survival across an
 * origin/profile change (separate OPFS), not just a reload. Ports
 * checked free of other task*** configs at authoring time (53175 /
 * 53177 unused; 53176 belongs to another task).
 */
export default defineConfig({
  testDir: "./tests",
  timeout: 300_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  workers: 1,
  use: {
    baseURL: "http://localhost:53175",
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
      command: "npx vite --port 53175 --strictPort",
      url: "http://localhost:53175",
      reuseExistingServer: false,
      timeout: 120_000,
    },
    {
      command: "npx vite --port 53177 --strictPort",
      url: "http://localhost:53177",
      reuseExistingServer: false,
      timeout: 120_000,
    },
  ],
  projects: [
    {
      name: "task565",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
