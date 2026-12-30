import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-781 focal GUI witness config: own vite port (53781) so the
 * shared dev server on :5173 is never reused or disturbed.
 * Journey: open a source file full-window, edit it, then try to
 * change tool — Cancel keeps draft, selection and editor focus;
 * Save-and-leave then returning recovers the file and cursor; the
 * agent read after saving matches the persisted content with no
 * execution granted by view changes alone; an external conflict
 * and a simulated write failure keep the draft with focus back in
 * the editor; Escape and keyboard-only navigation hold throughout.
 */

export default definePlaywrightConfig({
  timeout: 600_000,
  workers: 1,
  use: { baseURL: "http://localhost:53781", snapshotDir: "tests/baselines" },
  webServer: ["proxy", { vitePort: 53781 }],
  projects: [
    {
      name: "task781",
      testMatch: ["task781-code-editor-return.spec.ts"],
    },
  ],
});
