import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-757 focal GUI witness config: own vite port (53757) so the
 * shared dev server on :5173 is never reused or disturbed.
 * Journey: open the exact World level by identity (two levels sharing
 * the visible name "bosque-b"), return to the same World node and
 * framing, CLI/GUI parity on the resolved document + revision, and a
 * missing reference that explains the failure while keeping World.
 */

export default definePlaywrightConfig({
  timeout: 600_000,
  workers: 1,
  use: { baseURL: "http://localhost:53757", snapshotDir: "tests/baselines" },
  webServer: ["proxy", { vitePort: 53757 }],
  projects: [
    {
      name: "task757",
      testMatch: ["task757-world-open-level.spec.ts"],
    },
  ],
});
