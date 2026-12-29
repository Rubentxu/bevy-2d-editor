import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-760 focal GUI witness config: own vite port (53760) so the
 * shared dev server on :5173 is never reused or disturbed.
 * Journey: rig scope always visible across two instances (banner
 * identifier/effector/skin/vertex influences, local vs definition
 * controls), GUI/CLI parity for rig.set_ik_target /
 * rig.set_vertex_weight / rig.set_active_skin against rig.get
 * with an invalid weight preserving state, and instance-rotation
 * isolation with save + undo reverting only the expected edit.
 */

export default definePlaywrightConfig({
  timeout: 600_000,
  workers: 1,
  use: { baseURL: "http://localhost:53760", snapshotDir: "tests/baselines" },
  webServer: ["proxy", { vitePort: 53760 }],
  projects: [
    {
      name: "task760",
      testMatch: ["task760-rig-scope.spec.ts"],
    },
  ],
});
