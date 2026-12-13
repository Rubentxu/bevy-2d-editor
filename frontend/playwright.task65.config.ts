import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-65 dedicated cohort — runs only task65-png-route.spec.ts.
 * Own port 5226 (TASK-57/63 precedent: sibling worktrees may hold other
 * ports - 5217 task57, 5225 task63, 5226 task65). The vite dev server
 * runs the wasm-pack plugin, so Rust edits in editor-bevy need a
 * fresh server to rebuild the WASM glue.
 */
const WEB_CMD =
  process.env.TASK65_WEB_CMD ?? "npx vite --port 5226 --strictPort";

export default defineConfig({
  testDir: "./tests",
  testMatch: ["task65-*.spec.ts"],
  timeout: 300_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://localhost:5226",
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
      url: "http://localhost:5226",
      reuseExistingServer: false,
      timeout: 600_000,
    },
  ],
  projects: [
    {
      name: "chromium",
      // Viewport pinned after the device spread: a top-level `use.viewport`
      // is overridden by the device descriptor (1280x720), so the intended
      // 1600x1000 only applies when set here, after `devices[...]`.
      use: {
        ...devices["Desktop Chrome"],
        deviceScaleFactor: 1,
        viewport: { width: 1600, height: 1000 },
      },
    },
  ],
});
