import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-772 focal GUI witness config: own vite port (53772) so the
 * shared dev server on :5173 is never reused or disturbed.
 * Journey: open Colisiones full-window from Scene for an asymmetric
 * sprite (BottomLeft anchor, 2x1 scale), trace its alpha and overlay
 * contour/simplification/convex pieces, drag one vertex as a single
 * Rust operation, undo it in one step, refuse an invalid drag naming
 * the vertex while keeping the last valid bake, and reopen with
 * identical pivot/scale placement and vertices.
 */

export default definePlaywrightConfig({
  timeout: 600_000,
  workers: 1,
  use: { baseURL: "http://localhost:53772", snapshotDir: "tests/baselines" },
  webServer: ["proxy", { vitePort: 53772 }],
  projects: [
    {
      name: "task772",
      testMatch: ["task772-physics-studio.spec.ts"],
    },
  ],
});
