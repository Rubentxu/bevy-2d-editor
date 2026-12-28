import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-474 focal config: own vite port (53174) so the shared dev
 * server on :5173 is never reused or disturbed.
 */

export default definePlaywrightConfig({
  testMatch: "task474-multiselect.spec.ts",
  timeout: 300_000,
  workers: 1,
  use: { baseURL: "http://localhost:53174", snapshotDir: "tests/baselines", video: "off" },
  webServer: [
    "proxy",
    { vitePort: 53174 },
  ],
  projects: [
    {
      name: "task474",
    },
  ],
});
