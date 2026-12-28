import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-465 config: own vite port (53165) so the shared dev server
 * on :5173 is never reused or disturbed. Serves both the harness
 * spec (tests/task465-harness.html, no WASM) and the real-app spec
 * against the same dev build. Video stays off.
 */

export default definePlaywrightConfig({
  timeout: 300_000,
  workers: 1,
  use: { baseURL: "http://localhost:53165", snapshotDir: "tests/baselines", video: "off" },
  webServer: [
    "proxy",
    { vitePort: 53165 },
  ],
  projects: [
    {
      name: "task465",
    },
  ],
});
