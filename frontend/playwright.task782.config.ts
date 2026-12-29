import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-782 focal GUI witness config: own vite port (53782) so the shared
 * dev server on :5173 is never reused or disturbed.
 * Journey: from Escena locate a resource (search) and place two instances
 * (keyboard + drag to canvas), open its read-only definition window with a
 * header that distinguishes role/definition/override, contrast identity and
 * references with editor-scene-cli asset-open/instance-place/open across
 * reopen, keep the second instance untouched through a local edit+revert,
 * and explain missing-resource/incompatible-role refusals without mutating
 * the scene.
 */

export default definePlaywrightConfig({
  timeout: 600_000,
  workers: 1,
  use: { baseURL: "http://localhost:53782", snapshotDir: "tests/baselines" },
  webServer: ["proxy", { vitePort: 53782 }],
  projects: [
    {
      name: "task782",
      testMatch: ["task782-resource-definition.spec.ts"],
    },
  ],
});
