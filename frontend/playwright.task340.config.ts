import { defineConfig, devices } from "@playwright/test";

/**
 * TASK-340 lane (port 53189 — never the shared 5173 dev server).
 * Mirrors the task53 pattern: own Vite instance serving this tree.
 * Includes the TASK-340 specs plus the existing affected-route specs
 * (scene refresh/registry, status bar, runtime preview, animation
 * clips, toasts, rig/sprite studios, play overlay, asset catalog).
 */
export default defineConfig({
  testDir: "./tests",
  testMatch: [
    "task340-render-count.spec.ts",
    "task340-scenes-error.spec.ts",
    "task53-scene-refresh.spec.ts",
    "multi-scene.spec.ts",
    "task26-scene-rename.spec.ts",
    "task26-scene-rename-feature.spec.ts",
    "status-bar-region.spec.ts",
    "runtime-preview-v2.spec.ts",
    "task59-animation-clips.spec.ts",
    "task60-animation-logic.spec.ts",
    "task66-clip-markers.spec.ts",
    "task70-visible-failure-feedback.spec.ts",
    "task73-direct-logic-binding.spec.ts",
    "task82-clip-lifecycle.spec.ts",
    "ux-toasts.spec.ts",
    "rig-studio.spec.ts",
    "sprite-studio.spec.ts",
    "e2e-game-creation.spec.ts",
    "perf-asset-catalog.spec.ts",
  ],
  timeout: 300_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  retries: 0,
  use: {
    baseURL: "http://127.0.0.1:53189",
    headless: true,
  },
  webServer: [
    {
      command: "npx vite --port 53189 --strictPort --host 127.0.0.1",
      url: "http://127.0.0.1:53189",
      reuseExistingServer: false,
      timeout: 120_000,
      stdout: "ignore",
      stderr: "pipe",
    },
  ],
  projects: [{ name: "chromium", use: { ...devices["Desktop Chrome"] } }],
});
