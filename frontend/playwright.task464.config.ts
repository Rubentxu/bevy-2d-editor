import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-464 focal probe config: own vite port (53164) so the shared
 * dev server on :5173 is never reused or disturbed.
 */

export default definePlaywrightConfig({
  timeout: 300_000,
  workers: 1,
  use: { baseURL: "http://localhost:53164", snapshotDir: "tests/baselines", video: "off" },
  webServer: [
    "proxy",
    { vitePort: 53164 },
  ],
  projects: [
    {
      name: "task464",
    },
  ],
});
