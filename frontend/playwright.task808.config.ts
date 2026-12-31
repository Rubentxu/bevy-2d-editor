import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-808 focal GUI witness config: own vite port (53808) so
 * the shared dev server on :5173 is never reused or disturbed.
 * Journey: Gallery character-biped entry — generate the
 * TASK-785 result, read its provenance chain (kit/version/
 * seed/inputs/fingerprint + source entry), open the source
 * through the read-only path, and read the persisted rig
 * state back unchanged (no regeneration, no writes).
 */

export default definePlaywrightConfig({
  timeout: 600_000,
  workers: 1,
  use: { baseURL: "http://localhost:53808", snapshotDir: "tests/baselines" },
  webServer: ["proxy", { vitePort: 53808 }],
  projects: [
    {
      name: "task808",
      testMatch: ["task808-provenance.spec.ts"],
    },
  ],
});
