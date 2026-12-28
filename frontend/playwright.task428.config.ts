import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-428 GUI witness config: own vite port (53128) so the shared
 * dev server on :5173 is never reused or disturbed.
 */

export default definePlaywrightConfig({
  timeout: 300_000,
  workers: 1,
  use: { baseURL: "http://localhost:53128", snapshotDir: "tests/baselines" },
  webServer: [
    "proxy",
    { vitePort: 53128 },
  ],
  projects: [
    {
      name: "task428",
    },
  ],
});
