import { defineConfig, devices } from "@playwright/test";

/**
 * Browser-free fake cohort (TASK-297, audit 2026-12 H8).
 *
 * Runs the recording-fake specs task17-sceneapi-fake and
 * task18-asset-logic-fake, which use no `page` fixture anywhere:
 * they prove loading/error/undo/reparent (TASK-17) and typed
 * asset/logic errors (TASK-18) against the fakes in tests/helpers/
 * without opening a browser. AC1-AC3 in each spec header stand:
 * the fake complements and does not substitute the real-bridge
 * specs (task16-sceneapi-reparent, entity-drag-drop,
 * task18-asset-logic-api), which stay in the browser cohort.
 *
 * Only the execution lane changes (TASK-297): formerly these specs
 * ran inside the browser cohort, paying Vite + Chromium startup.
 * This config declares no webServer, so no Vite is started; with
 * no page fixture in any test, Playwright launches no browser.
 * The binding type gate remains the explicit-files tsc run in the
 * frontend-static-gates stage (full) / contracts stage.
 */
export default defineConfig({
  testDir: "./tests",
  testMatch: [
    "task17-sceneapi-fake.spec.ts",
    "task18-asset-logic-fake.spec.ts",
  ],
  timeout: 120_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    headless: true,
  },
  projects: [
    {
      name: "chromium",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
