import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-85 dedicated cohort — runs only task85-*.spec.ts.
 * Own port 5268 (TASK-65 precedent: sibling worktrees may hold other
 * ports - 5226 task65, 5268 task85). The vite dev server runs the
 * wasm-pack plugin, so Rust edits in editor-bevy need a fresh server
 * to rebuild the WASM glue.
 */
const WEB_CMD =
  process.env.TASK85_WEB_CMD ?? "npx vite --port 5268 --strictPort";

export default defineConfig({
  testDir: "./tests",
  testMatch: ["task85-*.spec.ts"],
  timeout: 300_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://localhost:5268",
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
      url: "http://localhost:5268",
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
