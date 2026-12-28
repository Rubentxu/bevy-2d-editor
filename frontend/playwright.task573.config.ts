import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-573 focal config: own vite port (53173) so the shared dev
 * server on :5173 is never reused or disturbed.
 */

export default definePlaywrightConfig({
  timeout: 300_000,
  workers: 1,
  use: { baseURL: "http://localhost:53173", snapshotDir: "tests/baselines", video: "off" },
  webServer: [
    "proxy",
    { vitePort: 53173 },
  ],
  projects: [
    {
      name: "task573",
    },
  ],
});
