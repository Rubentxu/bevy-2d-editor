import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-483 focal GUI witness config: own vite port (53183) so the
 * shared dev server on :5173 is never reused or disturbed.
 */

export default definePlaywrightConfig({
  testMatch: "task483-logic-read-health.spec.ts",
  timeout: 300_000,
  workers: 1,
  use: { baseURL: "http://localhost:53183", snapshotDir: "tests/baselines" },
  webServer: [
    "proxy",
    { vitePort: 53183 },
  ],
  projects: [
    {
      name: "task483",
    },
  ],
});
