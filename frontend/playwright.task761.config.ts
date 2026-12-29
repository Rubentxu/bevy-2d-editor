import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-761 focal GUI witness config: own vite port (53761) so the
 * shared dev server on :5173 is never reused or disturbed.
 * Journey: open the Animation tracks & poses window from the test
 * rig preserving selection, generate walk (twelve rotation lanes
 * plus the pelvis translation lane as query), play/pause/scrub
 * with a 10 s bridge-call measurement, back/exit/reopen keeping
 * the clip; GUI generate vs set_active_clip parity and sampling
 * at 0/mid/final under the clip loop mode; bone rename does not
 * change track identity (controls found by accessible name).
 */

export default definePlaywrightConfig({
  timeout: 600_000,
  workers: 1,
  use: { baseURL: "http://localhost:53761", snapshotDir: "tests/baselines" },
  webServer: ["proxy", { vitePort: 53761 }],
  projects: [
    {
      name: "task761",
      testMatch: ["task761-rig-animation-tracks.spec.ts"],
    },
  ],
});
