import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-759 focal GUI witness config: own vite port (53759) so the
 * shared dev server on :5173 is never reused or disturbed.
 * Journey: per-studio layout/focus recovery (Rigging panes vs
 * Scene dock), Ctrl+K availability in Scene and inside the studio,
 * background-chord/seam isolation, both themes at 200%.
 */

export default definePlaywrightConfig({
  timeout: 600_000,
  workers: 1,
  use: { baseURL: "http://localhost:53759", snapshotDir: "tests/baselines" },
  webServer: ["proxy", { vitePort: 53759 }],
  projects: [
    {
      name: "task759",
    },
  ],
});
