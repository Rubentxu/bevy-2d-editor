import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-568 focal config: own vite port (53168) so the shared dev
 * server on :5173 is never reused or disturbed.
 */

export default definePlaywrightConfig({
  timeout: 1_500_000,
  workers: 1,
  use: { baseURL: "http://localhost:53168", snapshotDir: "tests/baselines", video: "off" },
  webServer: [
    "proxy",
    { vitePort: 53168 },
  ],
  projects: [
    {
      name: "task568",
    },
  ],
});
