import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-774 focal GUI witness config: own vite port (53774) so the
 * shared dev server on :5173 is never reused or disturbed.
 * Journey: full-window Iluminación studio over the Sprite Studio
 * frame — toggle color/relief/normals/emissive, move the test
 * light across two opposite slopes (lit side inverts, sprite
 * revision untouched), paint a relief draft, cancel the guarded
 * leave, discard and reopen (document original restored), and
 * apply to a destination without material (typed limit shown).
 */

export default definePlaywrightConfig({
  timeout: 600_000,
  workers: 1,
  use: { baseURL: "http://localhost:53774", snapshotDir: "tests/baselines" },
  webServer: ["proxy", { vitePort: 53774 }],
  projects: [
    {
      name: "task774",
      testMatch: ["task774-illumination-studio.spec.ts"],
    },
  ],
});
