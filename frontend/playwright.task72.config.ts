import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-72 dedicated cohort — runs only task72-*.spec.ts.
 * Own port 5253 (task71 owns 5252; sibling worktrees may hold
 * other ports). Mirror of playwright.task71.config.ts. The vite
 * dev server runs the wasm-pack plugin, so the WASM glue is
 * rebuilt from this tree when the server starts.
 */
const WEB_CMD =
  process.env.TASK72_WEB_CMD ?? "npx vite --port 5253 --strictPort";

export default defineConfig({
  testDir: "./tests",
  testMatch: ["task72-*.spec.ts"],
  timeout: 600_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://localhost:5253",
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
      url: "http://localhost:5253",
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
        viewport: { width: 1280, height: 720 },
      },
    },
  ],
});
