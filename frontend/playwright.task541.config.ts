import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-541 config: own vite port (53141) so the shared dev server
 * on :5173 is never reused or disturbed.
 */

export default definePlaywrightConfig({
  timeout: 300_000,
  workers: 1,
  use: { baseURL: "http://localhost:53141", snapshotDir: "tests/baselines", video: "off" },
  webServer: [
    "proxy",
    { vitePort: 53141 },
  ],
  projects: [
    {
      name: "task541",
    },
  ],
});
