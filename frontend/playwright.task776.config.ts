import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-776 focal GUI witness config: own vite port (53776) so the shared
 * dev server on :5173 is never reused or disturbed.
 * Journey: full-window Sonido Studio — preset/seed/envelope editing,
 * play/stop preview, test pickup linked to the recipe, WAV export vs the
 * agent CLI `audio-render`, tick/single-emission/restart and absent
 * device typed limit.
 */

export default definePlaywrightConfig({
  timeout: 600_000,
  workers: 1,
  use: { baseURL: "http://localhost:53776", snapshotDir: "tests/baselines" },
  webServer: ["proxy", { vitePort: 53776 }],
  projects: [
    {
      name: "task776",
    },
  ],
});
