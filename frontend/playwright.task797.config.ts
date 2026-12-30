import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-797 focal config: own vite port (53797) so the shared dev
 * server on :5173 is never reused or disturbed. Runs the real-browser
 * logic lane test of the webmcp-real-session spec (WebMCP tools over
 * the graphic session: open, author a movement rule, validate, bind
 * to one actor, one fixed tick) with a single worker.
 */

export default definePlaywrightConfig({
  testMatch: "webmcp-real-session.spec.ts",
  grep: /logic tools over the real graphic session/,
  timeout: 600_000,
  workers: 1,
  use: {
    baseURL: "http://localhost:53797",
    snapshotDir: "tests/baselines",
    video: "off",
  },
  webServer: ["proxy", { vitePort: 53797 }],
  projects: [
    {
      name: "task797",
    },
  ],
});
