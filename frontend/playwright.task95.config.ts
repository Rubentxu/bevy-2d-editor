import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-95 dedicated cohort — runs only task95-*.spec.ts.
 * Own port 5280 (TASK-69 precedent: 5246 task69 — sibling worktrees
 * may hold other ports). The vite dev server runs the wasm-pack
 * plugin, so the WASM glue is rebuilt from this tree when the server
 * starts. Viewport 1280x800 matches the UX walkthrough (cycle 3)
 * where F4/F5/F6 were reported.
 */
const WEB_CMD =
  process.env.TASK95_WEB_CMD ?? "npx vite --port 5280 --strictPort";

export default defineConfig({
  testDir: "./tests",
  testMatch: ["task95-*.spec.ts"],
  timeout: 600_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://localhost:5280",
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
      url: "http://localhost:5280",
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
