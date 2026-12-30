import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-786 focal GUI witness config: own vite port (53786) so the
 * shared dev server on :5173 is never reused or disturbed.
 * Journey: review an agent proposal — per-component preview diffs,
 * jump to the affected entity, reject without writes; apply
 * confirmed against an independent read with capability/revision/
 * call-cost receipt; expired proposal refusal after the document
 * moves. Declarative lane only (no AI provider calls).
 */

export default definePlaywrightConfig({
  timeout: 600_000,
  workers: 1,
  use: { baseURL: "http://localhost:53786", snapshotDir: "tests/baselines" },
  webServer: ["proxy", { vitePort: 53786 }],
  projects: [
    {
      name: "task786",
      testMatch: ["task786-agent-proposal-review.spec.ts"],
    },
  ],
});
