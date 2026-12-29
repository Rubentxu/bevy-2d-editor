import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-763 focal GUI witness config: own vite port (53763) so the
 * shared dev server on :5173 is never reused or disturbed.
 * Journey: full-window Sprite Studio — centred zoomed canvas with
 * brush/eraser/fill/symmetry/opacity/frame strip, 8×8 @ 12 FPS
 * playback vs the sprite-batch CLI, canvas limits, pointer capture
 * loss, layer change, reopen and the New sprite guard.
 */

export default definePlaywrightConfig({
  timeout: 600_000,
  workers: 1,
  use: { baseURL: "http://localhost:53763", snapshotDir: "tests/baselines" },
  webServer: ["proxy", { vitePort: 53763 }],
  projects: [
    {
      name: "task763",
    },
  ],
});
