import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-561 focal config: own vite port (53161) so the shared dev
 * server on :5173 is never reused or disturbed.
 */

export default definePlaywrightConfig({
  timeout: 1_500_000,
  workers: 1,
  use: { baseURL: "http://localhost:53161", snapshotDir: "tests/baselines", video: "off" },
  webServer: [
    "proxy",
    { vitePort: 53161 },
  ],
  projects: [
    {
      name: "task561",
    },
  ],
});
