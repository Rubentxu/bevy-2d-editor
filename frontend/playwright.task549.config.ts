import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-549 focal config: own vite port (53160) so the shared dev
 * server on :5173 is never reused or disturbed.
 */

export default definePlaywrightConfig({
  timeout: 300_000,
  workers: 1,
  use: { baseURL: "http://localhost:53160", snapshotDir: "tests/baselines", video: "off" },
  webServer: [
    "proxy",
    { vitePort: 53160 },
  ],
  projects: [
    {
      name: "task549",
    },
  ],
});
