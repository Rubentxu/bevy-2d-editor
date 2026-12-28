import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-504 focal config: own vite port (53104) so the shared dev
 * server on :5173 is never reused or disturbed.
 */

export default definePlaywrightConfig({
  timeout: 300_000,
  workers: 1,
  use: { baseURL: "http://localhost:53104", snapshotDir: "tests/baselines", video: "off" },
  webServer: [
    "proxy",
    { vitePort: 53104 },
  ],
  projects: [
    {
      name: "task504",
    },
  ],
});
