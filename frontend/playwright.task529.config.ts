import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-529 focal config: NO webServer block — the spec spawns its
 * own `scripts/serve-bundle.mjs` processes on dedicated ports
 * (53129 primary, 53130 second origin) serving throwaway copies of
 * the built bundle under /tmp/task529, so tests can mutate the
 * served bytes (N → N+1 update) without touching the repo `dist/`
 * and never disturb the shared :5173 dev server.
 */
export default defineConfig({
  testDir: "./tests",
  testMatch: "pwa-install-update.spec.ts",
  timeout: 300_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  workers: 1,
  use: {
    headless: true,
    video: "off",
  },
  projects: [
    {
      name: "task529",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
