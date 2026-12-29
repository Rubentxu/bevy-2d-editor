import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-780 focal GUI witness config: own vite port (53780) so the
 * shared dev server on :5173 is never reused or disturbed.
 * Journey: open the bound graph from an actor full-screen, add and
 * wire a movement rule (actuator.set_velocity), leave to Scene and
 * return preserving node, selection and viewport framing, explain
 * a recorded activation down to its sensor and actuator; then an
 * incompatible node (descriptors gone) is reported and kept, and a
 * degraded graph bridge preserves the last valid graph paused —
 * no repeated failed probes — until Reconnect restores live reads.
 * AC2's Play/Player movement parity is accredited in Rust
 * (logic_recipes reproduction + play-window parity tests).
 */

export default definePlaywrightConfig({
  timeout: 600_000,
  workers: 1,
  use: { baseURL: "http://localhost:53780", snapshotDir: "tests/baselines" },
  webServer: ["proxy", { vitePort: 53780 }],
  projects: [
    {
      name: "task780",
      testMatch: ["task780-logic-graph-fullscreen.spec.ts"],
    },
  ],
});
