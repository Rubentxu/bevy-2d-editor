import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-89 dedicated cohort — runs only task89-*.spec.ts.
 * Own port 5270 (task69 precedent: 5246 task69, 5268 task85 —
 * sibling worktrees may hold other ports). The vite dev server runs
 * the wasm-pack plugin, so the WASM glue is rebuilt from this tree
 * when the server starts. The mock AI proxy on 11436 is the target
 * of the proxy-URL field proof (no __aiProxyUrlOverride involved).
 */
const WEB_CMD =
  process.env.TASK89_WEB_CMD ?? "npx vite --port 5270 --strictPort";

export default defineConfig({
  testDir: "./tests",
  testMatch: ["task89-*.spec.ts"],
  timeout: 600_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://localhost:5270",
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
      url: "http://localhost:5270",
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
