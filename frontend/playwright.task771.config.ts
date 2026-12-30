import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-771 focal GUI witness config: own vite port (53771) so the
 * shared dev server on :5173 is never reused or disturbed.
 * Journey: in Mundo, select a level, save a generation manifest,
 * choose a region, compare a candidate regeneration (IntGrid /
 * tiles / placements) against the current world, discard the
 * preview without mutating the level document (posterior bridge
 * re-read), repeat the same manifest to the same canonical hash,
 * surface the typed missing-seed error, and adopt the reviewed seed.
 */

export default definePlaywrightConfig({
  timeout: 600_000,
  workers: 1,
  use: { baseURL: "http://localhost:53771", snapshotDir: "tests/baselines" },
  webServer: ["proxy", { vitePort: 53771 }],
  projects: [
    {
      name: "task771",
      testMatch: ["task771-world-region-regen.spec.ts"],
    },
  ],
});
