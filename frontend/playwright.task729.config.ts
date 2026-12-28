import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-729 focal config: own vite port (53729) so the shared dev
 * server on :5173 is never reused or disturbed. Launches the
 * webmcp-real-session spec (real-browser WebMCP evidence over the
 * shared entity-mutation lane) with a single worker, per the
 * spec's own serialization contract.
 */

export default definePlaywrightConfig({
  timeout: 600_000,
  workers: 1,
  use: {
    baseURL: "http://localhost:53729",
    snapshotDir: "tests/baselines",
    video: "off",
  },
  webServer: ["proxy", { vitePort: 53729 }],
  projects: [
    {
      name: "task729",
    },
  ],
});
