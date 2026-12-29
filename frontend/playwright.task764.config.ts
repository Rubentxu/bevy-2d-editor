import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-764 focal GUI witness config: own vite port (53764) so the
 * shared dev server on :5173 is never reused or disturbed.
 * Journey: Atlas Studio inside the shared full-window StudioWindow —
 * three-pane workbench (sources | enlargeable sheets | options),
 * reciprocal source/rect selection, occupancy/coordinates/pending
 * plan, Rust plan parity with `editor-scene-cli atlas-pack` for
 * hero 32×24 + tile 16×24 @ padding 2, MaxRects/Grid/multi-sheet/
 * exceeded limits and undo.
 */

export default definePlaywrightConfig({
  timeout: 600_000,
  workers: 1,
  use: { baseURL: "http://localhost:53764", snapshotDir: "tests/baselines" },
  webServer: ["proxy", { vitePort: 53764 }],
  projects: [
    {
      name: "task764",
      testMatch: ["task764-atlas-window.spec.ts"],
    },
  ],
});
