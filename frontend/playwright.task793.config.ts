import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-793 focal GUI witness config: own vite port (53793) so the
 * shared dev server on :5173 is never reused or disturbed.
 * Journey: in the Playground, consult capabilities and distinguish
 * the published contract (inventory v4) from this session's
 * availability (ui-only = visual-only) and from the last effect
 * this panel checked (revision + cause after the starter flow;
 * unexercised lanes stay not-run).
 */

export default definePlaywrightConfig({
  timeout: 600_000,
  workers: 1,
  use: { baseURL: "http://localhost:53793", snapshotDir: "tests/baselines" },
  webServer: ["proxy", { vitePort: 53793 }],
  projects: [
    {
      name: "task793",
      testMatch: ["task793-capability-consultation.spec.ts"],
    },
  ],
});
