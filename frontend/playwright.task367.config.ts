import { defineConfig, devices } from "@playwright/test";
import { mkdirSync } from "node:fs";

/**
 * TASK-367 config: dedicated port 53167 (TASK-351/355/356 use
 * 53151/53155/53156; same rationale as the TASK-343/345 configs —
 * reuseExistingServer on 5173 can silently bind to another
 * worktree's Vite). testMatch lists the TASK-367 console-filter spec
 * plus the focal dock specs it must not regress (TASK-341 badges/
 * Output, TASK-343 Problems honesty, ux-dock tab navigation), all run
 * against this worktree's dev server. The server is started by hand
 * for the verification run (`npm run dev -- --port 53167
 * --strictPort`), hence reuseExistingServer: true.
 */
mkdirSync("/tmp/task367-shots", { recursive: true });

export default defineConfig({
  testDir: "./tests",
  testMatch: [
    "task367-console-filter.spec.ts",
    "task341-dock-badges-output.spec.ts",
    "task343-problems-validation-link.spec.ts",
  ],
  timeout: 600_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://localhost:53167",
    headless: true,
    snapshotDir: "tests/baselines",
  },
  webServer: [
    {
      command: "npm run dev -- --port 53167 --strictPort",
      url: "http://localhost:53167",
      reuseExistingServer: true,
      timeout: 180_000,
    },
  ],
  projects: [
    {
      name: "task367",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
