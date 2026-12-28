import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-546 focal GUI witness config: own vite port (53199) so the
 * shared dev server on :5173 is never reused or disturbed.
 */

export default definePlaywrightConfig({
  timeout: 300_000,
  workers: 1,
  use: { baseURL: "http://localhost:53199", snapshotDir: "tests/baselines" },
  webServer: [
    "proxy",
    { vitePort: 53199 },
  ],
  projects: [
    {
      name: "task546",
    },
  ],
});
