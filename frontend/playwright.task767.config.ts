import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-767 focal GUI witness config: own vite port (53767) so the
 * shared dev server on :5173 is never reused or disturbed.
 * Journey: open a regular-atlas Sprite2D clip from the Inspector on
 * entity A (frames + markers shown), assign and rename it with a
 * second entity following, CLI parity for
 * anim.clip_upsert/assign/marker_add/clip_rename, one marker firing
 * per crossing per actor, stop shows a single frame, invalid marker
 * range corrupts nothing, save/reload keeps references, and the
 * skeleton (bone) clips stay a separate store from sprite clips.
 */

export default definePlaywrightConfig({
  timeout: 600_000,
  workers: 1,
  use: { baseURL: "http://localhost:53767", snapshotDir: "tests/baselines" },
  webServer: ["proxy", { vitePort: 53767 }],
  projects: [
    {
      name: "task767",
      testMatch: ["task767-sprite-clips.spec.ts"],
    },
  ],
});
