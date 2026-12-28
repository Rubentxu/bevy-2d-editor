import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-523 focal config: TWO vite origins on own ports (53123 source,
 * 53124 clean destination) so the shared dev server on :5173 is never
 * reused or disturbed, and the round-trip proves survival across an
 * origin change (separate OPFS), not just a profile change.
 */

export default definePlaywrightConfig({
  timeout: 300_000,
  workers: 1,
  use: { baseURL: "http://localhost:53123", snapshotDir: "tests/baselines", video: "off" },
  webServer: [
    "proxy",
    { vitePort: 53123 },
    { vitePort: 53124 },
  ],
  projects: [
    {
      name: "task523",
    },
  ],
});
