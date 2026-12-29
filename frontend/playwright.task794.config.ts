import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-794 focal config: own vite port (53794) so the shared dev
 * server on :5173 is never reused or disturbed. Runs the real-browser
 * rig lane test of the webmcp-real-session spec (WebMCP + GUI against
 * the shared Rust golden) with a single worker.
 */

export default definePlaywrightConfig({
  testMatch: "webmcp-real-session.spec.ts",
  grep: /rig tools over the real graphic session/,
  timeout: 600_000,
  workers: 1,
  use: {
    baseURL: "http://localhost:53794",
    snapshotDir: "tests/baselines",
    video: "off",
  },
  webServer: ["proxy", { vitePort: 53794 }],
  projects: [
    {
      name: "task794",
    },
  ],
});
