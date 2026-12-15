import { Page } from "@playwright/test";

/**
 * Single readiness contract for Playwright specs. Waits for the WASM
 * engine to publish `window.__bevyEngineStarted === true`, which
 * `frontend/src/engine-bridge.ts` only sets after `start_engine` returned
 * without throwing and the Bevy App has finished its first frame.
 *
 * Replaces ad-hoc waitForFunction patterns that poll individual bridge
 * exports (some of which were exposed before start_engine ran and so
 * could be `undefined` instead of functions).
 */
export async function waitForEditorReady(
  page: Page,
  // 60s default calibrated for the PipelineK local authority (TASK-121):
  // the dev WASM (~283 MB uncompressed, rustc 1.99) under the `bld e2e` CPU
  // slice exceeded 30s of engine start during the full-cohort pipeline run
  // (task58 timeout), while the same spec passes standalone. GitHub runners
  // started within 30s. This only waits longer for the real readiness flag;
  // it does not weaken any assertion.
  timeoutMs: number = 60_000,
): Promise<void> {
  await page.waitForFunction(
    () => (window as any).__bevyEngineStarted === true,
    undefined,
    { timeout: timeoutMs },
  );
}