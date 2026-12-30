import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-795 focal config: own vite port (53795) so the shared dev
 * server on :5173 is never reused or disturbed. Runs the real-browser
 * animation lane test of the webmcp-real-session spec (WebMCP tools
 * over the graphic session: rename the shared clip, add its marker,
 * re-assign both entities, reload checks, session/revision guards)
 * with a single worker.
 */

export default definePlaywrightConfig({
  testMatch: "webmcp-real-session.spec.ts",
  grep: /sprite clip tools over the real graphic session/,
  timeout: 600_000,
  workers: 1,
  use: {
    baseURL: "http://localhost:53795",
    snapshotDir: "tests/baselines",
    video: "off",
  },
  webServer: ["proxy", { vitePort: 53795 }],
  projects: [
    {
      name: "task795",
    },
  ],
});
