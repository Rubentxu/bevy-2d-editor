import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-785 focal GUI witness config: own vite port (53785) so the
 * shared dev server on :5173 is never reused or disturbed.
 * Journey: Gallery character-biped entry — preview executes the
 * Rust blueprint generator with template/size/segments/seed,
 * Generate writes an origin-stamped editable rig instance into
 * the open document through the rig bridge, and Open in Rigging
 * shows the origin identity (kit, version, template, seed,
 * inputs, fingerprint) on the selected instance.
 */

export default definePlaywrightConfig({
  timeout: 600_000,
  workers: 1,
  use: { baseURL: "http://localhost:53785", snapshotDir: "tests/baselines" },
  webServer: ["proxy", { vitePort: 53785 }],
  projects: [
    {
      name: "task785",
      testMatch: ["task785-character-recipe.spec.ts"],
    },
  ],
});
