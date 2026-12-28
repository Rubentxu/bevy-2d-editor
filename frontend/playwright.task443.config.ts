import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-443 focal config: own vite port (53143) so the shared dev
 * server on :5173 is never reused or disturbed.
 */

export default definePlaywrightConfig({
  timeout: 300_000,
  workers: 1,
  use: { baseURL: "http://localhost:53143", snapshotDir: "tests/baselines" },
  webServer: [
    "proxy",
    { vitePort: 53143 },
  ],
  projects: [
    {
      name: "task443",
    },
  ],
});
