import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-97 dedicated cohort — runs only task97-*.spec.ts.
 * Own port 5281 (task92 precedent: 5277 task92, 5246 task69 —
 * sibling worktrees may hold other ports). The vite dev server runs
 * the wasm-pack plugin, so the WASM glue is rebuilt from this tree
 * when the server starts.
 */
const WEB_CMD =
  process.env.TASK97_WEB_CMD ?? "npx vite --port 5281 --strictPort";

export default defineConfig({
  testDir: "./tests",
  testMatch: ["task97-*.spec.ts"],
  timeout: 600_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://localhost:5281",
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
      url: "http://localhost:5281",
      reuseExistingServer: false,
      timeout: 600_000,
    },
  ],
  projects: [
    {
      name: "chromium",
      // Viewport pinned after the device spread: a top-level `use.viewport`
      // is overridden by the device descriptor (1280x720), so the intended
      // 1280x800 only applies when set here, after `devices[...]`.
      use: {
        ...devices["Desktop Chrome"],
        deviceScaleFactor: 1,
        viewport: { width: 1280, height: 800 },
      },
    },
  ],
});
