import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-768 focal GUI witness config: own vite port (53768) so the
 * shared dev server on :5173 is never reused or disturbed.
 * Journey: paint and reopen a texturised level through the full-window
 * Map studio (real OPFS texture, borders, undo, missing-image
 * diagnostic), driven by real UI controls against the real WASM bridge.
 */

export default definePlaywrightConfig({
  timeout: 600_000,
  workers: 1,
  use: { baseURL: "http://localhost:53768", snapshotDir: "tests/baselines" },
  webServer: ["proxy", { vitePort: 53768 }],
  projects: [
    {
      name: "task768",
      testMatch: ["task768-map-studio.spec.ts"],
    },
  ],
});
