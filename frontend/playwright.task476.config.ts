import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-476 focal config: own vite port (53176) so the shared dev
 * server on :5173 is never reused or disturbed. Boots only the
 * panel harness surface the specs need (task36-harness.html has no
 * WASM/app dependency); the Node-level cutoff spec ignores `page`.
 */
export default defineConfig({
  testDir: "./tests",
  testMatch: [
    "task476-hierarchy-search-cutoff.spec.ts",
    "task476-hierarchy-virtualized-search.spec.ts",
  ],
  timeout: 300_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  workers: 1,
  snapshotDir: "tests/baselines",
  use: {
    baseURL: "http://localhost:53176",
    headless: true,
  },
  webServer: [
    {
      command: "npx vite --port 53176 --strictPort",
      url: "http://localhost:53176",
      reuseExistingServer: false,
      timeout: 120_000,
    },
  ],
  projects: [
    {
      name: "task476",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
