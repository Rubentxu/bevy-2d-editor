import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-114 dedicated cohort — Escape from an Inspector field must
 * restore focus to an observable invoker, never BODY (residue of
 * TASK-97). Runs only task114-*.spec.ts.
 * Own port 5291 (task97 owns 5281; sibling worktrees may hold others).
 * The vite dev server runs the wasm-pack plugin, so the WASM glue is
 * rebuilt from this tree when the server starts.
 */
const WEB_CMD =
  process.env.TASK114_WEB_CMD ?? "npx vite --port 5291 --strictPort";

export default defineConfig({
  testDir: "./tests",
  testMatch: ["task114-*.spec.ts"],
  timeout: 600_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://localhost:5291",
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
      url: "http://localhost:5291",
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
