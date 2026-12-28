import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-559 focal config: own vite port (53159) so the shared dev
 * server on :5173 is never reused or disturbed.
 */

export default definePlaywrightConfig({
  timeout: 1_500_000,
  workers: 1,
  use: { baseURL: "http://localhost:53159", snapshotDir: "tests/baselines", video: "off" },
  webServer: [
    "proxy",
    { vitePort: 53159 },
  ],
  projects: [
    {
      name: "task559",
    },
  ],
});
