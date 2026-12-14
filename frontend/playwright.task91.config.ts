import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-91 dedicated cohort — runs only task91-*.spec.ts.
 * Own port 5275 (task69 precedent: 5246 task69, 5270 task89 —
 * sibling worktrees may hold other ports). The vite dev server runs
 * the wasm-pack plugin, so the WASM glue is rebuilt from this tree
 * when the server starts.
 */
const WEB_CMD =
  process.env.TASK91_WEB_CMD ?? "npx vite --port 5275 --strictPort";

export default defineConfig({
  testDir: "./tests",
  testMatch: ["task91-*.spec.ts"],
  timeout: 600_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://localhost:5275",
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
      url: "http://localhost:5275",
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
