import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-787 focal GUI witness config: own vite port (53787) so the
 * shared dev server on :5173 is never reused or disturbed.
 * Journey: from the Validation Center open a missing texture's
 * holder entity and a broken motion bond's Rig Studio by reference
 * and return to the same diagnostic; the doctor issue carries the
 * same code/resource/revision/cause as the agentic query; fixing
 * only the bond retires only its warning without resurrection; an
 * unresolvable issue stays copiable with no navigation offered.
 */

export default definePlaywrightConfig({
  timeout: 600_000,
  workers: 1,
  use: { baseURL: "http://localhost:53787", snapshotDir: "tests/baselines" },
  webServer: ["proxy", { vitePort: 53787 }],
  projects: [
    {
      name: "task787",
      testMatch: ["task787-diagnostic-navigation.spec.ts"],
    },
  ],
});
