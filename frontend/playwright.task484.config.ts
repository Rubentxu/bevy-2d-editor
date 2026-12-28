import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-484 config: own vite port (53184) so the shared dev server
 * on :5173 is never reused or disturbed.
 */

export default definePlaywrightConfig({
  timeout: 300_000,
  workers: 1,
  use: { baseURL: "http://localhost:53184", snapshotDir: "tests/baselines", video: "off" },
  webServer: [
    "proxy",
    { vitePort: 53184 },
  ],
  projects: [
    {
      name: "task484",
    },
  ],
});
