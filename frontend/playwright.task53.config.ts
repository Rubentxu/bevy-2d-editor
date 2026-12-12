import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-53 dedicated cohort — runs only task53-scene-refresh.spec.ts.
 * Own port 5213 (TASK-44 precedent: sibling worktrees may hold 5173).
 * The vite dev server runs the wasm-pack plugin, so a missing WASM
 * glue triggers a build on server start; Rust source edits in
 * editor-model/editor-bevy need a fresh server (or a touch of
 * crates/editor-wasm/src/lib.rs) to rebuild.
 */
const WEB_CMD =
  process.env.TASK53_WEB_CMD ?? "npx vite --port 5213 --strictPort";

export default defineConfig({
  testDir: "./tests",
  testMatch: ["task53-*.spec.ts"],
  timeout: 300_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://localhost:5213",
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
      url: "http://localhost:5213",
      reuseExistingServer: false,
      timeout: 600_000,
    },
  ],
  projects: [
    {
      name: "chromium",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
