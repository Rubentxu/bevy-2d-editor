import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-43 dedicated cohort — runs only task43-usage-budget.spec.ts.
 *
 * Why a separate config instead of playwright.full.config.ts: port 5173
 * was occupied by a sibling worktree's vite server during measurement
 * (protected process; not killed). This config pins its own port (5199,
 * same choice as the TASK-33 browser probe) and makes the server command
 * switchable so one spec measures both profiles honestly:
 *
 *   devserver (default):  npx vite --port 5199 --strictPort
 *   production:           TASK43_WEB_CMD="npx vite preview --port 5199 --strictPort"
 *                         (after `npx tsc && npx vite build`; do NOT use
 *                         `npm run build`, whose build:wasm step rebuilds
 *                         the --dev wasm over the release artifact)
 *
 * Label every run with TASK43_PROFILE=devserver|production.
 */
const WEB_CMD =
  process.env.TASK43_WEB_CMD ?? "npx vite --port 5199 --strictPort";

export default defineConfig({
  testDir: "./tests",
  testMatch: ["task43-usage-budget.spec.ts"],
  timeout: 120_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://localhost:5199",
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
      url: "http://localhost:5199",
      reuseExistingServer: true,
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
