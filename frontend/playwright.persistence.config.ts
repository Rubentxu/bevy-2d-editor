import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * Persistence cohort — runs OPFS/persistence tests.
 *
 * Uses the @persistence tag.
 *
 * Per spec §6.2:
 * - GIVEN OPFS is unavailable in the headless runner
 * - WHEN the persistence cohort runs
 * - THEN each persistence test is tagged with a tracked unblock condition
 *   or explicitly marked skipped with rationale per §B2 rule 5
 * - AND the rationale is machine-checkable by docs-check (Wave C2).
 */

export default definePlaywrightConfig({
  grep: /@persistence/,
  timeout: 120_000,
  // OPFS may be unavailable in headless; tests handle this gracefully.
  use: { baseURL: "http://localhost:5173" },
  webServer: [
    "proxy",
    "shared",
  ],
  projects: [
    {
      name: "chromium",
    },
  ],
});
