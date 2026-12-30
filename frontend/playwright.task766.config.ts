import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-766 focal GUI witness config: own vite port (53766) so the
 * shared dev server on :5173 is never reused or disturbed.
 * Journey: coherent color/normal/emissive delivery — choose maps
 * and variant, review absences before writing, effective
 * destination per sheet under the applied set, and honest
 * no-host wording (web generates no files). Native pixel/manifest
 * correspondence and dimension diagnostics are covered by the
 * Rust focal suite (atlas_texture_set_coherence).
 */

export default definePlaywrightConfig({
  timeout: 600_000,
  workers: 1,
  use: { baseURL: "http://localhost:53766", snapshotDir: "tests/baselines" },
  webServer: ["proxy", { vitePort: 53766 }],
  projects: [
    {
      name: "task766",
      testMatch: ["task766-atlas-set-delivery.spec.ts"],
    },
  ],
});
