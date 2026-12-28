import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-581 focal config: TWO vite origins on own ports (53181
 * source, 53182 second origin) so the shared dev server on :5173
 * is never reused or disturbed, and the port-change lane proves
 * OPFS does not follow across origins. Mirrors the TASK-523
 * config shape.
 */

export default definePlaywrightConfig({
  timeout: 300_000,
  workers: 1,
  use: { baseURL: "http://localhost:53181", snapshotDir: "tests/baselines", video: "off" },
  webServer: [
    "proxy",
    { vitePort: 53181 },
    { vitePort: 53182 },
  ],
  projects: [
    {
      name: "task581",
    },
  ],
});
