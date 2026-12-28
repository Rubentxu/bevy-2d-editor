import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-586 focal config: own vite port 53586 (never the shared
 * :5173 dev server), mirroring the TASK-581 config shape.
 */

export default definePlaywrightConfig({
  timeout: 900_000,
  workers: 1,
  use: { baseURL: "http://localhost:53586", snapshotDir: "tests/baselines", video: "off" },
  webServer: [
    "proxy",
    { vitePort: 53586 },
  ],
  projects: [
    {
      name: "task586",
    },
  ],
});
