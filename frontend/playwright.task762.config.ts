import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-762 focal GUI witness config: own vite port (53762) so the
 * shared dev server on :5173 is never reused or disturbed.
 * Journey: in the Animation tracks window, select chest
 * rotation key 3 by identity with the keyboard (focus +
 * ArrowRight from key 2), prove the scrub cursor cannot
 * retarget it, nudge the draft with ArrowUp, apply 0.37 rad
 * and read the persisted clip back (neighbours and pelvis
 * translation untouched), undo/redo through the panel, and
 * prove the translation lane offers no rotation editing and
 * an expired selection (clip unload) writes nothing.
 */

export default definePlaywrightConfig({
  timeout: 600_000,
  workers: 1,
  use: { baseURL: "http://localhost:53762", snapshotDir: "tests/baselines" },
  webServer: ["proxy", { vitePort: 53762 }],
  projects: [
    {
      name: "task762",
      testMatch: ["task762-rig-rotation-key.spec.ts"],
    },
  ],
});
