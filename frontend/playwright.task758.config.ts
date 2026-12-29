import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-758 focal GUI witness config: own vite port (53758) so the
 * shared dev server on :5173 is never reused or disturbed.
 * Journey: full-window studio route from Scene (Rigging first, Atlas
 * as second destination), entry via menu and Ctrl+Shift+G, dirty
 * draft guard, 1280x720 / 1500x960 layout and GUI/SDK rig parity.
 */

export default definePlaywrightConfig({
  timeout: 600_000,
  workers: 1,
  use: { baseURL: "http://localhost:53758", snapshotDir: "tests/baselines" },
  webServer: ["proxy", { vitePort: 53758 }],
  projects: [
    {
      name: "task758",
    },
  ],
});
