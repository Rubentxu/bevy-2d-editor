import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-765 focal GUI witness config: own vite port (53765) so the
 * shared dev server on :5173 is never reused or disturbed.
 * Journey: send a Sprite Studio frame to Atlas preserving provenance —
 * reference + revision bound to the flattened pixels, stale source
 * identified after a later change, Rust selection parity with the
 * native sprite-to-atlas CLI (dimensions + decoded crop bytes),
 * idempotent retries, removed origin / outside-project rejection
 * without overwriting the last valid result, and plan vs delegated
 * write in the web panel.
 */

export default definePlaywrightConfig({
  timeout: 600_000,
  workers: 1,
  use: { baseURL: "http://localhost:53765", snapshotDir: "tests/baselines" },
  webServer: ["proxy", { vitePort: 53765 }],
  projects: [
    {
      name: "task765",
      testMatch: ["task765-sprite-to-atlas.spec.ts"],
    },
  ],
});
