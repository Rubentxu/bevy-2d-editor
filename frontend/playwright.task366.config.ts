import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-366 config: dedicated port 53166 (same rationale as the
 * TASK-363 config's 53163: reuseExistingServer on 5173 can silently
 * bind to another worktree's Vite). testMatch lists the TASK-366
 * readable-labels spec plus the focal hierarchy/runtime specs it
 * must not regress, all run against this worktree's dev server.
 */
export default defineConfig({
  testDir: "./tests",
  testMatch: [
    "task366-readable-labels.spec.ts",
    "task29-hierarchy-search.spec.ts",
    "task29-hierarchy-index.spec.ts",
    "hierarchy-badges.spec.ts",
    "hierarchy-logic-actions.spec.ts",
    "task30-hierarchy-a11y.spec.ts",
    "task363-undo-selection.spec.ts",
    "task364-focus-order.spec.ts",
    "task32-semantic-tokens.spec.ts",
    "runtime-preview-v2.spec.ts",
    "task68-sprite-diagnostics.spec.ts",
    "inspector-zones.spec.ts",
  ],
  timeout: 600_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://localhost:53166",
    headless: true,
    snapshotDir: "tests/baselines",
  },
  webServer: [
    {
      command: "npm run dev -- --port 53166 --strictPort",
      url: "http://localhost:53166",
      reuseExistingServer: false,
      timeout: 180_000,
    },
  ],
  projects: [
    {
      name: "task366",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
