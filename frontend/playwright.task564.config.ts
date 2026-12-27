import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-564 focal config: own vite port (53164) so the shared dev
 * server on :5173 is never reused or disturbed. Runs the existing
 * TASK-96 GUI tile spec (real journey: create tileset, level and
 * tile layer, paint/erase, save, reopen) as the GUI-surface evidence
 * for LUMI-10 alongside the new native create op.
 */
export default defineConfig({
  testDir: "./tests",
  timeout: 900_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  workers: 1,
  use: {
    baseURL: "http://localhost:53164",
    headless: true,
    snapshotDir: "tests/baselines",
    video: "off",
  },
  webServer: [
    {
      command: "npx vite --port 53164 --strictPort",
      url: "http://localhost:53164",
      reuseExistingServer: false,
      timeout: 120_000,
    },
  ],
  projects: [
    {
      name: "task564",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
