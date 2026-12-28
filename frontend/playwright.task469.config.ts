import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-469 focal config: own vite port (53169) so the shared dev
 * server on :5173 is never reused or disturbed. Gate coverage of
 * this spec runs through the domain cohort config (the spec is
 * tagged @domain); this config is the focal lane.
 */

export default definePlaywrightConfig({
  timeout: 300_000,
  workers: 1,
  use: { baseURL: "http://localhost:53169", snapshotDir: "tests/baselines", video: "off" },
  webServer: [
    "proxy",
    { vitePort: 53169 },
  ],
  projects: [
    {
      name: "task469",
    },
  ],
});
