import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-71 dedicated cohort — runs only task71-*.spec.ts.
 * Own port 5252 (TASK-66/69/76 precedent: 5243/5246/5248 — sibling
 * worktrees may hold other ports). The vite dev server runs the
 * wasm-pack plugin, so the WASM glue is rebuilt from this tree when
 * the server starts.
 */
const WEB_CMD =
  process.env.TASK71_WEB_CMD ?? "npx vite --port 5252 --strictPort";

export default defineConfig({
  testDir: "./tests",
  testMatch: ["task71-*.spec.ts"],
  timeout: 600_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://localhost:5252",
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
      url: "http://localhost:5252",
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
