import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-547 focal config: own vite port (53147) so the shared dev
 * server on :5173 is never reused or disturbed.
 */

export default definePlaywrightConfig({
  timeout: 300_000,
  workers: 1,
  use: { baseURL: "http://localhost:53147", snapshotDir: "tests/baselines", video: "off" },
  webServer: [
    "proxy",
    { vitePort: 53147 },
  ],
  projects: [
    {
      name: "task547",
    },
  ],
});
