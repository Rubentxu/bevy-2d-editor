import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-79 dedicated cohort — runs only task79-*.spec.ts.
 * Spirit mirror of playwright.task69.config.ts. Own port 5265
 * (verified free at authoring time). The vite dev server runs the
 * wasm-pack plugin, so the WASM glue is rebuilt from this tree
 * when the server starts.
 */
const WEB_CMD =
  process.env.TASK79_WEB_CMD ?? "npx vite --port 5265 --strictPort";

export default defineConfig({
  testDir: "./tests",
  testMatch: ["task79-*.spec.ts"],
  timeout: 600_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://localhost:5265",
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
      url: "http://localhost:5265",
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
