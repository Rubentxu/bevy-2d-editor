import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-138 config: dedicated port 5299 (same rationale as the
 * TASK-28 config's 5175: reuseExistingServer on 5173 can silently
 * bind to another worktree's Vite). testMatch lists the TASK-138
 * journey plus the scene/save regression specs so they run
 * against this worktree's server via positional file filters.
 */
export default defineConfig({
  testDir: "./tests",
  testMatch: [
    "task138-unsaved-guard.spec.ts",
    "task28-document-navigation.spec.ts",
    "task27-document-navigation.spec.ts",
    "task26-scene-rename.spec.ts",
    "task38-opfs-interruption.spec.ts",
    "multi-scene.spec.ts",
    "mode-context-bar.spec.ts",
  ],
  timeout: 120_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://localhost:5299",
    headless: true,
    snapshotDir: "tests/baselines",
  },
  webServer: [
    {
      command: "npx vite --port 5299 --strictPort",
      url: "http://localhost:5299",
      reuseExistingServer: false,
      timeout: 60_000,
    },
  ],
  projects: [
    {
      name: "task138",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
