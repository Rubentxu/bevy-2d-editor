import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-777 focal GUI witness config: own vite port (53777) so the
 * shared dev server on :5173 is never reused or disturbed.
 * Journey: dedicated HUD localization window — key tree, search,
 * parallel en/es resolve with fallback, lost-variable flag on
 * hud.lives, pseudolocalized HUD with Rust estimate vs canvas real
 * measurement, revision-guarded edit, Volver preserving key + HUD
 * screen, and the PO export/import roundtrip with idempotent
 * unchanged reimport.
 */

export default definePlaywrightConfig({
  timeout: 600_000,
  workers: 1,
  use: { baseURL: "http://localhost:53777", snapshotDir: "tests/baselines" },
  webServer: ["proxy", { vitePort: 53777 }],
  projects: [
    {
      name: "task777",
      testMatch: ["task777-localization-hud.spec.ts"],
    },
  ],
});
