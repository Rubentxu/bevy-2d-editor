import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-76 dedicated cohort — runs only task76-*.spec.ts.
 * Own port 5248 (TASK-66/67/68/69 precedent: 5243/5244/5245/5246 —
 * sibling worktrees may hold other ports). The vite dev server runs
 * the wasm-pack plugin, so the WASM glue is rebuilt from this tree
 * when the server starts.
 */
const WEB_CMD =
  process.env.TASK76_WEB_CMD ?? "npx vite --port 5248 --strictPort";

export default defineConfig({
  testDir: "./tests",
  testMatch: ["task76-*.spec.ts"],
  timeout: 600_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://localhost:5248",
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
      command: WEB_CMD,
      url: "http://localhost:5248",
      reuseExistingServer: false,
      timeout: 600_000,
    },
  ],
  projects: [
    {
      name: "chromium",
      use: {
        ...devices["Desktop Chrome"],
        deviceScaleFactor: 1,
        viewport: { width: 1600, height: 1000 },
      },
    },
  ],
});
