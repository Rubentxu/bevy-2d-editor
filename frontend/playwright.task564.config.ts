import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-564 focal config: own vite port (53164) so the shared dev
 * server on :5173 is never reused or disturbed. Runs the existing
 * TASK-96 GUI tile spec (real journey: create tileset, level and
 * tile layer, paint/erase, save, reopen) as the GUI-surface evidence
 * for LUMI-10 alongside the new native create op.
 */

export default definePlaywrightConfig({
  timeout: 900_000,
  workers: 1,
  use: { baseURL: "http://localhost:53164", snapshotDir: "tests/baselines", video: "off" },
  webServer: [
    { vitePort: 53164 },
  ],
  projects: [
    {
      name: "task564",
    },
  ],
});
