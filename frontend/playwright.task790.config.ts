import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-790 focal GUI witness config: own vite port (53790) so the
 * shared dev server on :5173 is never reused or disturbed.
 * Journey: Diagnóstico table (unit/interval/origin, initial vs hot
 * split, GPU explicitly not measured), 30 real Atlas studio
 * alternations with p50/p95 opening + bridge-call/response/slow-
 * frame aggregates written to docs/testing/task790-studio-cost.json,
 * then zero residual studio work after close and hidden-view
 * sampling pause while the studio covers the scene.
 */

export default definePlaywrightConfig({
  timeout: 600_000,
  workers: 1,
  use: { baseURL: "http://localhost:53790", snapshotDir: "tests/baselines" },
  webServer: ["proxy", { vitePort: 53790 }],
  projects: [
    {
      name: "task790",
      testMatch: ["task790-studio-cost.spec.ts"],
    },
  ],
});
