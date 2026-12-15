import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-117 dedicated cohort — runs only task117-*.spec.ts.
 * Own port 5292 (TASK-96 owns 5282, TASK-98 owns 5283, TASK-116 owns
 * 5284; sibling worktrees may hold other ports). The vite dev server
 * runs the wasm-pack plugin, so the WASM glue is rebuilt from this
 * tree when the server starts. Viewport 1280x800 (UX walkthrough).
 */
const WEB_CMD =
  process.env.TASK117_WEB_CMD ?? "npx vite --port 5292 --strictPort";

export default defineConfig({
  testDir: "./tests",
  testMatch: ["task117-*.spec.ts"],
  timeout: 600_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://localhost:5292",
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
      url: "http://localhost:5292",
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
        viewport: { width: 1280, height: 800 },
      },
    },
  ],
});
