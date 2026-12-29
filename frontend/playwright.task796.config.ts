import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-796 focal config: own vite port (53796) so the shared dev
 * server on :5173 is never reused or disturbed. Runs the real-browser
 * level lane test of the webmcp-real-session spec (WebMCP tools over
 * the graphic session: open A, open B, create+paint in B, reopen
 * checks, session/revision guards) with a single worker.
 */

export default definePlaywrightConfig({
  testMatch: "webmcp-real-session.spec.ts",
  grep: /level tools over the real graphic session/,
  timeout: 600_000,
  workers: 1,
  use: {
    baseURL: "http://localhost:53796",
    snapshotDir: "tests/baselines",
    video: "off",
  },
  webServer: ["proxy", { vitePort: 53796 }],
  projects: [
    {
      name: "task796",
    },
  ],
});
