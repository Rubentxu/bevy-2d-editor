import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-770 focal GUI witness config: own vite port (53770) so the
 * shared dev server on :5173 is never reused or disturbed.
 * Journey: full-window World topology editing (entity docks
 * collapsed, minimap + layout policies + directed edit edges
 * visible), save, open one level by reference and return with the
 * same node/framing; destination deleted in another revision
 * surfaces a topology warning while unsaved changes survive, and
 * cancelling a dirty exit keeps every change.
 */

export default definePlaywrightConfig({
  timeout: 600_000,
  workers: 1,
  use: { baseURL: "http://localhost:53770", snapshotDir: "tests/baselines" },
  webServer: ["proxy", { vitePort: 53770 }],
  projects: [
    {
      name: "task770",
      testMatch: ["task770-world-fullscreen.spec.ts"],
    },
  ],
});
