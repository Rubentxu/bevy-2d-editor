import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-455 focal GUI witness config: own vite port (53155) so the
 * shared dev server on :5173 is never reused or disturbed.
 */

export default definePlaywrightConfig({
  timeout: 300_000,
  workers: 1,
  use: { baseURL: "http://localhost:53155", snapshotDir: "tests/baselines" },
  webServer: [
    "proxy",
    { vitePort: 53155 },
  ],
  projects: [
    {
      name: "task455",
    },
  ],
});
