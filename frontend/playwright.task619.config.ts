import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-619 focal GUI config: own vite port (53619) so the shared
 * dev server on :5173 is never reused or disturbed.
 */

export default definePlaywrightConfig({
  timeout: 600_000,
  workers: 1,
  use: { baseURL: "http://localhost:53619", snapshotDir: "tests/baselines", video: "off" },
  webServer: [
    "proxy",
    { vitePort: 53619 },
  ],
  projects: [
    {
      name: "task619",
    },
  ],
});
