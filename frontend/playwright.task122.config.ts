import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-122 config: dedicated port 5176 (same rationale as the TASK-27/
 * TASK-28 configs: the shared configs' reuseExistingServer on 5173 can
 * silently bind to another worktree's Vite and serve stale WASM).
 * testMatch lists the TASK-122 probe, the 200-file listing budget spec,
 * and the code-files regression spec so they run against this
 * worktree's server via positional file filters.
 */
export default defineConfig({
  testDir: "./tests",
  testMatch: [
    "perf-source-bridge-envelope.spec.ts",
    "perf-project-source-listing.spec.ts",
    "code-files-no-flood.spec.ts",
    "code-editor.spec.ts",
    "asset-pipeline.spec.ts",
  ],
  timeout: 240_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://localhost:5176",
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
      command: "npx vite --port 5176 --strictPort",
      url: "http://localhost:5176",
      reuseExistingServer: false,
      timeout: 120_000,
    },
  ],
  projects: [
    {
      name: "task122",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
