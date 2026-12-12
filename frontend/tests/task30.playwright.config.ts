import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-30 local config — mirror of task36.playwright.config.ts on an
 * isolated port (5220) so concurrent task worktrees do not collide
 * on the shared domain port. The harness page needs no WASM build.
 */
export default defineConfig({
  testDir: "./",
  testMatch: ["task30-hierarchy-a11y.spec.ts"],
  timeout: 120_000,
  expect: { timeout: 15_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://localhost:5220",
    headless: true,
    snapshotDir: "./baselines",
  },
  webServer: [
    {
      command: "node fixtures/mock-ai-proxy.mjs",
      url: "http://localhost:11436/health",
      reuseExistingServer: true,
      timeout: 10_000,
      stdout: "ignore",
      stderr: "pipe",
    },
    {
      // Config lives in tests/, so point Vite's root at frontend/.
      command: "npx vite .. --port 5220 --strictPort",
      url: "http://localhost:5220",
      reuseExistingServer: false,
      timeout: 60_000,
    },
  ],
  projects: [
    {
      name: "chromium",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
