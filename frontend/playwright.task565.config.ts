import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-565 focal config: TWO vite origins on own ports (53175 source,
 * 53177 clean destination) so the shared dev server on :5173 is never
 * reused or disturbed, and the LUMI restore proves survival across an
 * origin/profile change (separate OPFS), not just a reload. Ports
 * checked free of other task*** configs at authoring time (53175 /
 * 53177 unused; 53176 belongs to another task).
 */

export default definePlaywrightConfig({
  timeout: 300_000,
  workers: 1,
  use: { baseURL: "http://localhost:53175", snapshotDir: "tests/baselines", video: "off" },
  webServer: [
    "proxy",
    { vitePort: 53175 },
    { vitePort: 53177 },
  ],
  projects: [
    {
      name: "task565",
    },
  ],
});
