import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-444 focal config: own vite port (53144) so the shared dev
 * server on :5173 is never reused or disturbed.
 */

export default definePlaywrightConfig({
  timeout: 300_000,
  workers: 1,
  use: { baseURL: "http://localhost:53144", snapshotDir: "tests/baselines" },
  webServer: [
    "proxy",
    { vitePort: 53144 },
  ],
  projects: [
    {
      name: "task444",
    },
  ],
});
