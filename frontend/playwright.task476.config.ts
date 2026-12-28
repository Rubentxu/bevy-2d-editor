import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-476 focal config: own vite port (53176) so the shared dev
 * server on :5173 is never reused or disturbed. Boots only the
 * panel harness surface the specs need (task36-harness.html has no
 * WASM/app dependency); the Node-level cutoff spec ignores `page`.
 */

export default definePlaywrightConfig({
  testMatch: [
    "task476-hierarchy-search-cutoff.spec.ts",
    "task476-hierarchy-virtualized-search.spec.ts",
  ],
  timeout: 300_000,
  workers: 1,
  snapshotDir: "tests/baselines",
  use: { baseURL: "http://localhost:53176" },
  webServer: [
    { vitePort: 53176 },
  ],
  projects: [
    {
      name: "task476",
    },
  ],
});
