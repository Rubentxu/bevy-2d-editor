import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-96 dedicated cohort — runs only task96-*.spec.ts.
 * Own port 5282 (TASK-95 precedent: 5280 task95). The vite dev server
 * runs the wasm-pack plugin, so the WASM glue is rebuilt from this
 * tree when the server starts. Viewport 1280x800 (UX walkthrough).
 */
const WEB_CMD =
  process.env.TASK96_WEB_CMD ?? "npx vite --port 5282 --strictPort";

export default defineConfig({
  testDir: "./tests",
  testMatch: ["task96-*.spec.ts"],
  timeout: 600_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://localhost:5282",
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
      url: "http://localhost:5282",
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
