import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-778 focal GUI witness config: own vite port (53778) so the
 * shared dev server on :5173 is never reused or disturbed.
 * Journey: full-window screen-flow studio — select menu/pause/
 * settings nodes, modify a valid transition and drive keyboard
 * preview navigation with it, save/reopen through the Rust
 * ScreenFlowConfig contract conserving order and destination, and
 * a broken link that names its origin edge and blocks the save
 * while pause→settings→back→resume preserves level and selection.
 */

export default definePlaywrightConfig({
  timeout: 600_000,
  workers: 1,
  use: { baseURL: "http://localhost:53778", snapshotDir: "tests/baselines" },
  webServer: ["proxy", { vitePort: 53778 }],
  projects: [
    {
      name: "task778",
      testMatch: ["task778-screen-flow-window.spec.ts"],
    },
  ],
});
