import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-88 dedicated cohort — runs only task88-*.spec.ts.
 * Own port 5273 (task87 precedent: 5272 task87, 5246 task69 — sibling
 * worktrees may hold other ports). The vite dev server runs the
 * wasm-pack plugin, so the WASM glue is rebuilt from this tree when
 * the server starts. Viewport pinned to 1280x800: the density defects
 * (F3/F4/F8) are measured at that size.
 */
const WEB_CMD =
  process.env.TASK88_WEB_CMD ?? "npx vite --port 5273 --strictPort";

export default defineConfig({
  testDir: "./tests",
  testMatch: ["task88-*.spec.ts"],
  timeout: 600_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://localhost:5273",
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
      url: "http://localhost:5273",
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
