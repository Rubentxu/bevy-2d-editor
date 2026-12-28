import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-448 focal probe config: own vite port (53148) so the shared
 * dev server on :5173 is never reused or disturbed.
 */

export default definePlaywrightConfig({
  timeout: 300_000,
  workers: 1,
  use: { baseURL: "http://localhost:53148", snapshotDir: "tests/baselines", video: "off" },
  webServer: [
    "proxy",
    { vitePort: 53148 },
  ],
  projects: [
    {
      name: "task448",
    },
  ],
});
