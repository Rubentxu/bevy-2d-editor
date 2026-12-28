import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-512 focal GUI witness config: own vite port (53112) so the
 * shared dev server on :5173 is never reused or disturbed.
 */

export default definePlaywrightConfig({
  timeout: 300_000,
  workers: 1,
  use: { baseURL: "http://localhost:53112", snapshotDir: "tests/baselines" },
  webServer: [
    "proxy",
    { vitePort: 53112 },
  ],
  projects: [
    {
      name: "task512",
    },
  ],
});
