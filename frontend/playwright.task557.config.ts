import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-557 focal config: own vite port (53157) so the shared dev
 * server on :5173 is never reused or disturbed.
 */

export default definePlaywrightConfig({
  timeout: 600_000,
  workers: 1,
  use: { baseURL: "http://localhost:53157", snapshotDir: "tests/baselines", video: "off" },
  webServer: [
    "proxy",
    { vitePort: 53157 },
  ],
  projects: [
    {
      name: "task557",
    },
  ],
});
