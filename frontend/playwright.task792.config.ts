import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-792 focal GUI config: own vite port (53792) so the shared
 * dev server on :5173 is never reused or disturbed.
 * Journey: import the gravedad campaign, edit pickup_1.x in the
 * Inspector, save, export the backup and read the persisted bytes.
 */

export default definePlaywrightConfig({
  timeout: 600_000,
  workers: 1,
  use: {
    baseURL: "http://localhost:53792",
    snapshotDir: "tests/baselines",
    video: "off",
  },
  webServer: ["proxy", { vitePort: 53792 }],
  projects: [
    {
      name: "task792",
      testMatch: ["task792-gravedad-edit.spec.ts"],
    },
  ],
});
