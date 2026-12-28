import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-589 focal config: own vite port (53589) so the shared dev
 * server on :5173 is never reused or disturbed (TASK-561 pattern).
 */

export default definePlaywrightConfig({
  timeout: 1_500_000,
  workers: 1,
  use: { baseURL: "http://localhost:53589", snapshotDir: "tests/baselines", video: "off" },
  webServer: [
    "proxy",
    { vitePort: 53589 },
  ],
  projects: [
    {
      name: "task589",
    },
  ],
});
