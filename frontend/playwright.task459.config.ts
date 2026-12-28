import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-459 focal GUI witness config: own vite port (53159) so the
 * shared dev server on :5173 is never reused or disturbed.
 */

export default definePlaywrightConfig({
  testMatch: "task459-logic-capability.spec.ts",
  timeout: 300_000,
  workers: 1,
  use: { baseURL: "http://localhost:53159", snapshotDir: "tests/baselines" },
  webServer: [
    "proxy",
    { vitePort: 53159 },
  ],
  projects: [
    {
      name: "task459",
    },
  ],
});
