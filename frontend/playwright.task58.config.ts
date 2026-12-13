import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-58 dedicated cohort — runs only task58-sprite-material.spec.ts.
 * Own port 5218 (sibling worktrees may hold other ports). The vite dev
 * server runs the wasm-pack plugin, so Rust edits in editor-bevy need a
 * fresh server to rebuild the WASM glue.
 */
const WEB_CMD =
  process.env.TASK58_WEB_CMD ?? "npx vite --port 5218 --strictPort";

export default defineConfig({
  testDir: "./tests",
  testMatch: ["task58-*.spec.ts"],
  timeout: 300_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://localhost:5218",
    headless: true,
    viewport: { width: 1600, height: 1000 },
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
      url: "http://localhost:5218",
      reuseExistingServer: false,
      timeout: 600_000,
    },
  ],
  projects: [
    {
      name: "chromium",
      use: { ...devices["Desktop Chrome"], deviceScaleFactor: 1 },
    },
  ],
});
