import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-697 focal config: own vite port (53197) so the shared dev
 * server on :5173 is never reused or disturbed. Runs the real-UI
 * discard/save guard journey (TASK-138) and the switch-guard
 * Cancel journey (TASK-444) against the real WASM bridge.
 * TASK-746: migrated to the shared factory (TASK-726) keeping the
 * 53197 literals; resolved config is identical to the legacy form.
 */
export default definePlaywrightConfig({
  timeout: 300_000,
  workers: 1,
  use: { baseURL: "http://localhost:53197", snapshotDir: "tests/baselines" },
  webServer: [
    "proxy",
    { vitePort: 53197 },
  ],
  projects: [
    {
      name: "task697",
    },
  ],
});
