import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-365 config: dedicated port 53165 (same rationale as the
 * TASK-364 config's 53164: reuseExistingServer on 5173 can silently
 * bind to another worktree's Vite). testMatch lists the TASK-365
 * cheat-sheet/palette spec plus the focal help/shortcut/palette
 * specs it must not regress (ux-cheatsheet, ux-commands,
 * task95-command-palette, task91-menu-honesty, keyboard-shortcuts),
 * all run against
 *
 * Known failure in keyboard-shortcuts: the undo/redo screenshot
 * baseline (TASK-100) predates TASK-366's hierarchy-label changes,
 * and measured 9239 differing px (tolerance 200) on this tree; the
 * functional undo/redo assertions pass. TASK-365 touches no
 * hierarchy rendering. Baseline refresh is not TASK-365 scope.
 * this worktree's dev server.
 */
export default defineConfig({
  testDir: "./tests",
  testMatch: [
    "task365-cheatsheet.spec.ts",
    "ux-cheatsheet.spec.ts",
    "ux-commands.spec.ts",
    "task95-command-palette.spec.ts",
    "task91-menu-honesty.spec.ts",
    "keyboard-shortcuts.spec.ts",
  ],
  timeout: 600_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://localhost:53165",
    headless: true,
    snapshotDir: "tests/baselines",
  },
  webServer: [
    {
      command: "npm run dev -- --port 53165 --strictPort",
      url: "http://localhost:53165",
      reuseExistingServer: false,
      timeout: 180_000,
    },
  ],
  projects: [
    {
      // "chromium" (not "task365") so screenshot baselines shared
      // with the full config (keyboard-shortcuts undo/redo roundtrip)
      // resolve to the existing committed baseline filenames.
      name: "chromium",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
