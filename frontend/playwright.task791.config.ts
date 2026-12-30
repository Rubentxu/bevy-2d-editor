import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-791 focal GUI witness config: own vite port (53791) so the shared
 * dev server on :5173 is never reused or disturbed.
 * Journey: Entrega (Build Game) tracked by ONE operation id — opening
 * facts (start scene / campaign entry, dependency diagnostics,
 * Linux target), preparation phases + cancellation by id, the
 * pending host request without a host, stale/outside refusals,
 * previous-package preservation after a controlled failure, and
 * the native plan/stale parity lane over the real downloaded
 * package (editor-build-cli). Native assembly/export execution
 * stays with TASK-586's spec; here it is NOT_RUN by design.
 */

export default definePlaywrightConfig({
  timeout: 600_000,
  workers: 1,
  use: { baseURL: "http://localhost:53791", snapshotDir: "tests/baselines", video: "off" },
  webServer: ["proxy", { vitePort: 53791 }],
  projects: [
    {
      name: "task791",
      testMatch: ["task791-build-track.spec.ts"],
    },
  ],
});
