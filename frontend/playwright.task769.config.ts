import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-769 focal GUI witness config: own vite port (53769) so the
 * shared dev server on :5173 is never reused or disturbed.
 * Journey: preview a terrain rule (IntGrid intention vs automatic
 * result in the same framing, affected-only highlight), cancel without
 * applying, then apply idempotently — driven by real UI controls
 * against the real WASM bridge.
 */

export default definePlaywrightConfig({
  timeout: 600_000,
  workers: 1,
  use: { baseURL: "http://localhost:53769", snapshotDir: "tests/baselines" },
  webServer: ["proxy", { vitePort: 53769 }],
  projects: [
    {
      name: "task769",
      testMatch: ["task769-auto-layer-preview.spec.ts"],
    },
  ],
});
