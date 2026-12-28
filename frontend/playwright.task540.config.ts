import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-540 focal GUI witness config: own vite port (53140) so the
 * shared dev server on :5173 is never reused or disturbed.
 */

export default definePlaywrightConfig({
  testMatch: "task540-inspector-validation.spec.ts",
  timeout: 300_000,
  workers: 1,
  use: { baseURL: "http://localhost:53140", snapshotDir: "tests/baselines" },
  webServer: [
    "proxy",
    { vitePort: 53140 },
  ],
  projects: [
    {
      name: "task540",
    },
  ],
});
