import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-453 focal config: own vite port (53153) so the shared dev
 * server on :5173 is never reused or disturbed.
 */

export default definePlaywrightConfig({
  testMatch: "task453-logicbinding-problems.spec.ts",
  timeout: 300_000,
  workers: 1,
  use: { baseURL: "http://localhost:53153", snapshotDir: "tests/baselines" },
  webServer: [
    "proxy",
    { vitePort: 53153 },
  ],
  projects: [
    {
      name: "task453",
    },
  ],
});
