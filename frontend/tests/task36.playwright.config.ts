import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-36 local config — mirror of playwright.domain.config.ts on an
 * isolated port (5219). The shared domain config reuses whatever
 * answers on 5173 (`reuseExistingServer`), which collides when
 * several task worktrees run concurrently: the harness page then
 * resolves against a sibling worktree's Vite. Strict port, no reuse.
 */
export default defineConfig({
  testDir: "./",
  testMatch: ["task36-hierarchy-virtualization.spec.ts"],
  timeout: 240_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://localhost:5219",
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
      command: "npx vite .. --port 5219 --strictPort",
      url: "http://localhost:5219",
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
