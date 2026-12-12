import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-44 dedicated cohort — runs only task44-revision-events.spec.ts
 * (and the temporary probe during BEFORE measurement).
 *
 * Own port 5210 (TASK-43 precedent: sibling worktrees may hold 5173).
 * The vite dev server runs the wasm-pack plugin, so Rust changes to
 * editor-bevy/editor-model rebuild on server start.
 */
const WEB_CMD =
  process.env.TASK44_WEB_CMD ?? "npx vite --port 5210 --strictPort";

export default defineConfig({
  testDir: "./tests",
  testMatch: ["task44-*.spec.ts"],
  timeout: 180_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://localhost:5210",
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
      url: "http://localhost:5210",
      reuseExistingServer: true,
      timeout: 180_000,
    },
  ],
  projects: [
    {
      name: "chromium",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
