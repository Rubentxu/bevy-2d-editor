import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-810 focal config: own vite port (53810) so the shared dev
 * server on :5173 is never reused or disturbed. Launches the
 * entity-create parity spec (GUI / real WebMCP CDP / native CLI
 * from empty copies) with a single worker, per the WebMCP
 * serialization contract.
 */

export default definePlaywrightConfig({
  timeout: 600_000,
  workers: 1,
  use: {
    baseURL: "http://localhost:53810",
    snapshotDir: "tests/baselines",
    video: "off",
  },
  webServer: ["proxy", { vitePort: 53810 }],
  projects: [
    {
      name: "task810",
    },
  ],
});
