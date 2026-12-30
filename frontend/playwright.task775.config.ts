import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-775 focal GUI witness config: own vite port (53775) so the
 * shared dev server on :5173 is never reused or disturbed.
 * Journey: from the Inspector, fix Flash/Dissolve parameters by GUI
 * and by the Rust components route, open the Scene-vs-Player material
 * comparison at one shared frame instant, accredit the visual
 * result at two instants, recover the selection on close, and name
 * the missing texture resource + affected destinations.
 */

export default definePlaywrightConfig({
  timeout: 600_000,
  workers: 1,
  use: { baseURL: "http://localhost:53775", snapshotDir: "tests/baselines" },
  webServer: ["proxy", { vitePort: 53775 }],
  projects: [
    {
      name: "task775",
      testMatch: ["task775-sprite-material-compare.spec.ts"],
      // TASK-58 pixel probes assume the wide 1600x1000 canvas.
      use: { viewport: { width: 1600, height: 1000 } },
    },
  ],
});
