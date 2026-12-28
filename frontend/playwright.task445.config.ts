import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-445 focal probe config: own vite port (53145) so the shared
 * dev server on :5173 is never reused or disturbed. Video stays
 * off — the probe verifies semantic results in the document
 * snapshot and live-region/toast text, never a recording (AC1).
 */

export default definePlaywrightConfig({
  timeout: 300_000,
  workers: 1,
  use: { baseURL: "http://localhost:53145", snapshotDir: "tests/baselines", video: "off" },
  webServer: [
    "proxy",
    { vitePort: 53145 },
  ],
  projects: [
    {
      name: "task445",
    },
  ],
});
