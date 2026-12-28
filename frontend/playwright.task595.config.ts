import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-595 focal GUI witness config: own vite port (53595) so the
 * shared dev server on :5173 is never reused or disturbed.
 */

export default definePlaywrightConfig({
  testMatch: "task595-logic-degraded-recovery.spec.ts",
  timeout: 600_000,
  workers: 1,
  use: { baseURL: "http://localhost:53595", snapshotDir: "tests/baselines" },
  webServer: [
    "proxy",
    { vitePort: 53595 },
  ],
  projects: [
    {
      name: "task595",
    },
  ],
});
