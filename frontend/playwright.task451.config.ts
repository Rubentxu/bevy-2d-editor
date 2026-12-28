import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-451 focal config: own vite port (53151) so the shared dev
 * server on :5173 is never reused or disturbed.
 */

export default definePlaywrightConfig({
  testMatch: "task451-duplicate-key.spec.ts",
  timeout: 300_000,
  workers: 1,
  use: { baseURL: "http://localhost:53151", snapshotDir: "tests/baselines" },
  webServer: [
    "proxy",
    { vitePort: 53151 },
  ],
  projects: [
    {
      name: "task451",
    },
  ],
});
