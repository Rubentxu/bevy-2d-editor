import { resolve } from "node:path";
import { definePlaywrightConfig } from "./playwright.factory.ts";

/**
 * TASK-522 focal config: serves ONLY the built bundle bytes with the
 * minimal static server (`scripts/serve-bundle.mjs`) on its own port
 * (53122) — no Vite dev/preview server, never the shared :5173.
 * Point `TASK522_BUNDLE_ROOT` at an extracted copy (e.g. the unpacked
 * web tarball) to prove the bundle works without a checkout; it
 * defaults to this repo's `dist/`.
 *
 * Hand-written over the factory (TASK-726): the webServer entry is
 * computed (bundle root/port templates), so it passes through as a
 * raw entry instead of a vitePort preset.
 */
const bundleRoot = process.env.TASK522_BUNDLE_ROOT ?? resolve("dist");
const port = 53122;

export default definePlaywrightConfig({
  testMatch: "bundle-autonomous.spec.ts",
  timeout: 300_000,
  workers: 1,
  use: { baseURL: `http://127.0.0.1:${port}`, video: "off" },
  webServer: [
    {
      command: `node scripts/serve-bundle.mjs "${bundleRoot}" --port ${port} --host 127.0.0.1`,
      url: `http://127.0.0.1:${port}/`,
      reuseExistingServer: false,
      timeout: 30_000,
      stdout: "pipe",
      stderr: "pipe",
    },
  ],
  projects: [
    {
      name: "task522",
    },
  ],
});
