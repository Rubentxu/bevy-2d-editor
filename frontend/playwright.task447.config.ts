import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-447 focal config: own vite port (53147) so the shared dev
 * server on :5173 is never reused or disturbed. Video stays OFF —
 * the course regression verifies visual + semantic effects in the
 * DOM/document snapshot, never a recording (AC1/AC2). Gate
 * coverage runs through the domain cohort config instead; this
 * config is the focal/impact-selected lane.
 */

export default definePlaywrightConfig({
  timeout: 300_000,
  workers: 1,
  use: { baseURL: "http://localhost:53147", snapshotDir: "tests/baselines", video: "off" },
  webServer: [
    "proxy",
    { vitePort: 53147 },
  ],
  projects: [
    {
      name: "task447",
    },
  ],
});
