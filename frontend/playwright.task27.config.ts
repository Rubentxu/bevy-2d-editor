import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-27 spike config: dedicated port 5174 because the shared
 * domain config's reuseExistingServer on 5173 can bind to another
 * worktree's Vite (observed during the spike).
 */
export default defineConfig({
  testDir: "./tests",
  testMatch: ["task27-document-navigation.spec.ts"],
  timeout: 120_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://localhost:5174",
    headless: true,
    snapshotDir: "tests/baselines",
  },
  webServer: [
    {
      command: "npx vite --port 5174 --strictPort",
      url: "http://localhost:5174",
      reuseExistingServer: false,
      timeout: 60_000,
    },
  ],
  projects: [
    {
      name: "task27",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
