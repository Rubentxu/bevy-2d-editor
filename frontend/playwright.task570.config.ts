import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-570 focal config: own vite port (53170) so the shared dev
 * server on :5173 is never reused or disturbed.
 */

export default definePlaywrightConfig({
  timeout: 900_000,
  workers: 1,
  use: { baseURL: "http://localhost:53170", snapshotDir: "tests/baselines", video: "off" },
  webServer: [
    "proxy",
    { vitePort: 53170 },
  ],
  projects: [
    {
      name: "task570",
    },
  ],
});
