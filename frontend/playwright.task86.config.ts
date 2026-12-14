import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-86 dedicated cohort — runs only task86-*.spec.ts.
 * Own port 5271 (mirror of playwright.task69.config.ts: 5271 was
 * verified free when this config was authored). The vite dev server
 * runs the wasm-pack plugin, so the WASM glue is rebuilt from this
 * tree when the server starts.
 */
const WEB_CMD =
  process.env.TASK86_WEB_CMD ?? "npx vite --port 5271 --strictPort";

export default defineConfig({
  testDir: "./tests",
  testMatch: ["task86-*.spec.ts"],
  timeout: 600_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://localhost:5271",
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
      url: "http://localhost:5271",
      reuseExistingServer: false,
      timeout: 600_000,
    },
  ],
  projects: [
    {
      name: "chromium",
      // Viewport pinned after the device spread: a top-level `use.viewport`
      // is overridden by the device descriptor (1280x720), so the intended
      // 1600x1000 only applies when set here, after `devices[...]`.
      use: {
        ...devices["Desktop Chrome"],
        deviceScaleFactor: 1,
        viewport: { width: 1600, height: 1000 },
      },
    },
  ],
});
