import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-821 focal GUI witness config: own vite port (53821) so the
 * shared dev server on :5173 is never reused or disturbed.
 * Journey: Studio E2-02 guarded atlas repack — pivot + padding
 * preview with impact (trim/page/uses/affected clips), confirm
 * remapping clip frames by piece identity, and the negative
 * control (clip edited between preview and confirm refuses).
 */

export default definePlaywrightConfig({
  timeout: 600_000,
  workers: 1,
  use: { baseURL: "http://localhost:53821", snapshotDir: "tests/baselines" },
  webServer: ["proxy", { vitePort: 53821 }],
  projects: [
    {
      name: "task821",
      testMatch: ["task821-atlas-repack.spec.ts"],
    },
  ],
});
