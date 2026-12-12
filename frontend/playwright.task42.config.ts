import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-42 dedicated cohort — first-contact keyboard/a11y validation.
 *
 * Production profile (default and only intended mode here):
 *   npx tsc && npx vite build   (release WASM from wasm-pack; see spec header)
 *   TASK42_PROFILE=production npx playwright test \
 *     --config=playwright.task42.config.ts
 * serves the built bundle via `npx vite preview` on port 5221 — never the
 * vite dev server. Pinned port avoids collisions with sibling worktrees
 * on 5173.
 */
export default defineConfig({
  testDir: "./tests",
  testMatch: ["task42-*.spec.ts"],
  timeout: 180_000,
  expect: { timeout: 30_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://localhost:5221",
    headless: true,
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
      command: "npx vite preview --port 5221 --strictPort",
      url: "http://localhost:5221",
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
