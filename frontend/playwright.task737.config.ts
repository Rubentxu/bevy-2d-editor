import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-737 focal GUI witness config: own vite port (53737) so the
 * shared dev server on :5173 is never reused or disturbed.
 * Journeys: task472 rejected/verified entity selection,
 * task484 undo/redo round trips, task456 asset add-entity,
 * floating-panel-content dock/float composition.
 */

export default definePlaywrightConfig({
  timeout: 600_000,
  workers: 1,
  use: { baseURL: "http://localhost:53737", snapshotDir: "tests/baselines" },
  webServer: [
    "proxy",
    { vitePort: 53737 },
  ],
  projects: [
    {
      name: "task737",
    },
  ],
});
