import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-788 focal GUI witness config: own vite port (53788) so the
 * shared dev server on :5173 is never reused or disturbed.
 * Journey: enter Play, pause from the banner, step tick-by-tick
 * watching actor/camera/input/resources, short jump + landing
 * stepped, blur repeats no input, Stop restores selection /
 * zoom / authoring history and the authored document, pending
 * runtime changes read clean, and a second Play run starts at
 * the authored spawn with a fresh tick and no stale events.
 */

export default definePlaywrightConfig({
  timeout: 600_000,
  workers: 1,
  use: { baseURL: "http://localhost:53788", snapshotDir: "tests/baselines" },
  webServer: ["proxy", { vitePort: 53788 }],
  projects: [
    {
      name: "task788",
      testMatch: ["task788-play-tick-inspection.spec.ts"],
    },
  ],
});
