import { defineConfig, devices } from "@playwright/test";
import type { PlaywrightTestConfig } from "@playwright/test";

/**
 * Declarative Playwright config factory (TASK-726, R26 b47).
 *
 * Every `playwright*.config.ts` is a thin declaration over this
 * factory: the file keeps, as literals, exactly the parts with
 * scenario identity — project names, testMatch/grep/testIgnore,
 * timeouts, workers, ports and multi-origin web servers — and the
 * factory owns the boilerplate all 82 configs repeated (testDir,
 * expect timeout, retries, Desktop Chrome device, the mock-AI-proxy
 * and vite webServer entries). Keeping the declarations literal in
 * each config file is load-bearing: the static inventory
 * (tools/pipeline-inventory/spec-coverage.mjs, configProjects)
 * reads project/testMatch/grep declarations from the config text
 * without spawning Playwright, and the --list discovery contrast
 * (playwright-discovery.mjs) checks those declarations against
 * real discovery. A config that hid them behind computed values
 * would read as declaring nothing.
 *
 * webServer presets (the exact entries every cohort/focal config
 * repeated, verified identical across the 82 pre-factory configs):
 * - "proxy":        node tests/fixtures/mock-ai-proxy.mjs on
 *                   http://localhost:11436/health (reuse, 10 s).
 * - "shared":       `npx vite` on the shared :5173 dev server
 *                   (reuseExistingServer, 60 s).
 * - { vitePort: P }: own-port `npx vite --port P --strictPort`
 *                   (no reuse, 120 s) — focal configs never disturb
 *                   the shared :5173 server.
 * - { previewPort: P }: `npx vite preview --port P --strictPort`
 *                   (no reuse, 60 s) — production-profile lane.
 * - a raw entry object passes through unchanged (escape hatch for
 *   the one-off serve-bundle server, task522).
 * Omitting `webServer` keeps the no-webServer shape (task529,
 * whose spec spawns its own servers).
 *
 * Defaults shared by every pre-factory config: testDir "./tests",
 * expect timeout 60_000, retries 0, fullyParallel false, headless
 * true. Projects always use the Desktop Chrome device; a project's
 * `use` in the spec carries only deviations (viewport pins,
 * baseURL for the preview lane).
 */

export interface PlaywrightWebServerEntry {
  command: string;
  url: string;
  reuseExistingServer?: boolean;
  timeout?: number;
  stdout?: string;
  stderr?: string;
}

export type PlaywrightWebServerSpec =
  | "proxy"
  | "shared"
  | { vitePort: number }
  | { previewPort: number }
  | PlaywrightWebServerEntry;

// The `use` deviations configs actually declare. `snapshotDir` and
// `video` ride along here (every pre-factory config set them under
// `use`; the resolved config object is preserved byte-for-byte —
// see the TASK-726 before/after snapshot comparison in the task
// evidence), even though this @playwright/test version's
// PlaywrightTestOptions type does not list them.
export interface PlaywrightUseSpec {
  baseURL?: string;
  snapshotDir?: string;
  video?: string;
  headless?: boolean;
  viewport?: { width: number; height: number };
  deviceScaleFactor?: number;
  [option: string]: unknown;
}

export interface PlaywrightProjectSpec {
  name: string;
  testMatch?: string | string[];
  testIgnore?: string | string[];
  grep?: RegExp;
  workers?: number;
  timeout?: number;
  use?: PlaywrightUseSpec;
}

export interface PlaywrightConfigSpec {
  testMatch?: string | string[];
  testIgnore?: string | string[];
  grep?: RegExp;
  timeout: number;
  fullyParallel?: boolean;
  workers?: number;
  snapshotDir?: string;
  use?: PlaywrightUseSpec;
  webServer?: PlaywrightWebServerSpec[];
  projects: PlaywrightProjectSpec[];
}

const PROXY_ENTRY: PlaywrightWebServerEntry = {
  command: "node tests/fixtures/mock-ai-proxy.mjs",
  url: "http://localhost:11436/health",
  reuseExistingServer: true,
  timeout: 10_000,
  stdout: "ignore",
  stderr: "pipe",
};

function expandWebServer(spec: PlaywrightWebServerSpec): PlaywrightWebServerEntry {
  if (spec === "proxy") return { ...PROXY_ENTRY };
  if (spec === "shared") {
    return {
      command: "npx vite",
      url: "http://localhost:5173",
      reuseExistingServer: true,
      timeout: 60_000,
    };
  }
  if ("vitePort" in spec) {
    return {
      command: `npx vite --port ${spec.vitePort} --strictPort`,
      url: `http://localhost:${spec.vitePort}`,
      reuseExistingServer: false,
      timeout: 120_000,
    };
  }
  if ("previewPort" in spec) {
    return {
      command: `npx vite preview --port ${spec.previewPort} --strictPort`,
      url: `http://localhost:${spec.previewPort}`,
      reuseExistingServer: false,
      timeout: 60_000,
    };
  }
  return spec;
}

export function definePlaywrightConfig(spec: PlaywrightConfigSpec) {
  const config = {
    testDir: "./tests",
    ...(spec.testMatch !== undefined ? { testMatch: spec.testMatch } : {}),
    ...(spec.testIgnore !== undefined ? { testIgnore: spec.testIgnore } : {}),
    ...(spec.grep !== undefined ? { grep: spec.grep } : {}),
    timeout: spec.timeout,
    expect: { timeout: 60_000 },
    fullyParallel: spec.fullyParallel ?? false,
    retries: 0,
    ...(spec.workers !== undefined ? { workers: spec.workers } : {}),
    ...(spec.snapshotDir !== undefined ? { snapshotDir: spec.snapshotDir } : {}),
    use: { headless: true, ...spec.use },
    ...(spec.webServer !== undefined ? { webServer: spec.webServer.map(expandWebServer) } : {}),
    projects: spec.projects.map((p) => ({
      name: p.name,
      ...(p.testMatch !== undefined ? { testMatch: p.testMatch } : {}),
      ...(p.testIgnore !== undefined ? { testIgnore: p.testIgnore } : {}),
      ...(p.grep !== undefined ? { grep: p.grep } : {}),
      ...(p.workers !== undefined ? { workers: p.workers } : {}),
      ...(p.timeout !== undefined ? { timeout: p.timeout } : {}),
      use: { ...devices["Desktop Chrome"], ...p.use },
    })),
  };
  return defineConfig(config as PlaywrightTestConfig);
}
