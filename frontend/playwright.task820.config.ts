import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-820 focal GUI witness config: own vite port (53820) so the
 * shared dev server on :5173 is never reused or disturbed.
 * Journey: buffered sprite stroke (preview / cancel / confirm as
 * one operation), visibility regeneration, fast line + 8x zoom
 * precision, palette auto-pencil, eyedropper, layer duplicate/move.
 */

export default definePlaywrightConfig({
  timeout: 600_000,
  workers: 1,
  use: { baseURL: "http://localhost:53820", snapshotDir: "tests/baselines" },
  webServer: ["proxy", { vitePort: 53820 }],
  projects: [
    {
      name: "task820",
      testMatch: ["task820-sprite-stroke.spec.ts"],
    },
  ],
});
