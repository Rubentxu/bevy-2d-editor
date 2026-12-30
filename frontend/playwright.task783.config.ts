import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-783 focal GUI witness config: own vite port (53783) so the shared
 * dev server on :5173 is never reused or disturbed.
 * Journey: select by hierarchy and viewport, gizmo-drag an entity,
 * edit a component in the Inspector, round-trip through a full-window
 * studio (keyboard entry/exit, wheel isolation) and back — transform,
 * camera and selection recovered with the movement applied exactly
 * once; GUI drag under a rotated/scaled parent contrasted with
 * editor-scene-cli entity-get/component-set-field; deleted entity and
 * fallen bridge never reported as success.
 */

export default definePlaywrightConfig({
  timeout: 600_000,
  workers: 1,
  use: { baseURL: "http://localhost:53783", snapshotDir: "tests/baselines" },
  webServer: ["proxy", { vitePort: 53783 }],
  projects: [
    {
      name: "task783",
      testMatch: ["task783-scene-return.spec.ts"],
    },
  ],
});
