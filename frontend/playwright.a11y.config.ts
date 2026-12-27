import { defineConfig, devices } from "@playwright/test";

/**
 * Accessibility cohort — runs axe-core accessibility tests.
 *
 * Uses the @accessibility tag (existing in ux-a11y.spec.ts).
 * axe-core dependency already present in workspace.
 *
 * Per spec §6.2, the accessibility cohort:
 * - GIVEN the accessibility cohort
 * - WHEN run against the seeded state
 * - THEN axe violations are reported with the same set of selectors
 *   across three runs.
 *
 * TASK-110: wired to CI per PR. One confessed, bounded axe debt lives
 * in `ux-a11y.spec.ts` (KNOWN_DEBT): `color-contrast` on the two
 * `.kbd-hint` spans (4.08:1 vs 4.5:1 required). The rule itself is NOT
 * disabled here; the spec filters only those two nodes and fails on
 * any other critical/serious node. See the spec header for the
 * justification and the product CSS location.
 *
 * TASK-554: task544-icon-names-escape (@accessibility focal spec,
 * UX wave) absorbed here; playwright.task544.config.ts does not
 * exist — its declared cohort is this config.
 */
export default defineConfig({
  testDir: "./tests",
  testMatch: ["ux-a11y.spec.ts", "a11y-critical-paths.spec.ts", "task544-icon-names-escape.spec.ts"],
  timeout: 120_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://localhost:5173",
    headless: true,
  },
  webServer: [
    {
      command: "node tests/fixtures/mock-ai-proxy.mjs",
      url: "http://localhost:11436/health",
      reuseExistingServer: true,
      timeout: 10_000,
      stdout: "ignore",
      stderr: "pipe",
    },
    {
      command: "npx vite",
      url: "http://localhost:5173",
      reuseExistingServer: true,
      timeout: 60_000,
    },
  ],
  projects: [
    {
      name: "chromium",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
