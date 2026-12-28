/**
 * Headless node proof for TASK-697 (R26 b06): Discard must keep its
 * real semantics when the WASM export is missing.
 *
 * What is real: `createDiscardBridgeBindings` /
 * `detectDiscardCapability` from engine-bridge.ts (the exact factory
 * `doInitEngine` registers) and `sceneDiscardAndSwitch` /
 * `sceneDiscardChanges` / `sceneSwitchCommit` from scenes.ts over
 * the live gateway singleton. What is simulated: the loaded WASM
 * module and the registry bindings (in-memory fakes recording every
 * call). The degraded fixture mirrors a WASM build that exports
 * `scene_switch_commit` but NEITHER discard binding.
 *
 * Contract asserted:
 * - Without the discard binding, both service calls reject with
 *   the typed `DiscardExportUnavailableError`
 *   (`code === "export_not_available"`, the canonical
 *   capability-unavailable lane) and `scene_switch_commit` is
 *   NEVER invoked — no commit substitute, so no mutation ran and
 *   the caller keeps draft and dialog.
 * - The bridge factory registers no discard wrapper for a module
 *   lacking the exports (TASK-459 pattern), and registers both —
 *   routed through the success emitter — when present.
 * - With the real binding present, Discard calls it (and only it);
 *   an explicit `sceneSwitchCommit` call still commits, so the
 *   Save lane is untouched.
 */

import {
  createDiscardBridgeBindings,
  detectDiscardCapability,
  DiscardExportUnavailableError,
  getEngineBridge,
} from "../engine-bridge";
import {
  __resetEditorGatewayForTests,
  EXPORT_NOT_AVAILABLE_CODE,
  isExportUnavailableError,
} from "./EditorGateway";
import {
  sceneDiscardAndSwitch,
  sceneDiscardChanges,
  sceneSwitchCommit,
} from "./scenes";

// ── tiny assertion helpers (same pattern as bridge-call.test.ts) ──────────

let assertions = 0;

function check(condition: boolean, label: string): void {
  assertions += 1;
  if (!condition) throw new Error(`assertion failed: ${label}`);
  console.log(`ok ${assertions} - ${label}`);
}

function eq(actual: unknown, expected: unknown, label: string): void {
  assertions += 1;
  const a = JSON.stringify(actual);
  const e = JSON.stringify(expected);
  if (a !== e) {
    throw new Error(`assertion failed: ${label} (got ${a}, want ${e})`);
  }
  console.log(`ok ${assertions} - ${label}`);
}

async function captureRejection(p: Promise<unknown>): Promise<unknown> {
  try {
    await p;
    return null;
  } catch (e) {
    return e;
  }
}

function recorder(): { calls: string[]; fn: (id: string) => string } {
  const calls: string[] = [];
  return {
    calls,
    fn: (id: string) => {
      calls.push(id);
      return "";
    },
  };
}

// ── bridge factory: degraded and complete modules ─────────────────────────

function proofBridgeFactory(): void {
  const commit = recorder();
  const degradedModule: Record<string, unknown> = {
    scene_switch_commit: commit.fn,
  };

  const capability = detectDiscardCapability(degradedModule);
  check(!capability.available, "factory: degraded module is unavailable");
  eq(
    capability.missing,
    ["scene_discard_and_switch", "discard_scene_changes"],
    "factory: degraded module misses both discard exports",
  );

  let emitted = 0;
  const emit = <T>(result: T): T => {
    emitted += 1;
    return result;
  };
  const degradedBindings = createDiscardBridgeBindings(degradedModule, emit);
  eq(
    Object.keys(degradedBindings),
    [],
    "factory: degraded module registers no discard binding",
  );
  eq(commit.calls, [], "factory: degraded module never calls commit");
  eq(emitted, 0, "factory: degraded module emits no success event");

  const discardSwitch = recorder();
  const discardInPlace = recorder();
  const completeModule: Record<string, unknown> = {
    scene_switch_commit: commit.fn,
    scene_discard_and_switch: discardSwitch.fn,
    discard_scene_changes: discardInPlace.fn,
  };
  check(
    detectDiscardCapability(completeModule).available,
    "factory: complete module is available",
  );
  const bindings = createDiscardBridgeBindings(completeModule, emit);
  eq(
    Object.keys(bindings).sort(),
    ["discard_scene_changes", "scene_discard_and_switch"],
    "factory: complete module registers both discard bindings",
  );

  bindings.scene_discard_and_switch("scene-b");
  bindings.discard_scene_changes("scene-a");
  eq(discardSwitch.calls, ["scene-b"], "factory: discard-and-switch routed");
  eq(discardInPlace.calls, ["scene-a"], "factory: discard-in-place routed");
  eq(commit.calls, [], "factory: discard never falls back to commit");
  eq(emitted, 2, "factory: each discard emits on success");
}

// ── service layer over the live registry ──────────────────────────────────

function installWindowStub(): void {
  (globalThis as unknown as { window: unknown }).window = {
    __bevyEngineStarted: true,
    dispatchEvent: () => true,
  };
}

async function proofServiceDegraded(): Promise<void> {
  installWindowStub();
  const registry = getEngineBridge();
  const commit = recorder();
  delete registry.scene_discard_and_switch;
  delete registry.discard_scene_changes;
  registry.scene_switch_commit = commit.fn;
  __resetEditorGatewayForTests();

  const switchError = await captureRejection(sceneDiscardAndSwitch("scene-b"));
  check(
    switchError instanceof DiscardExportUnavailableError,
    "service degraded: discard-and-switch rejects typed",
  );
  const typed = switchError as DiscardExportUnavailableError;
  eq(
    typed.code,
    EXPORT_NOT_AVAILABLE_CODE,
    "service degraded: typed error carries the capability code",
  );
  eq(
    typed.exportName,
    "scene_discard_and_switch",
    "service degraded: typed error names the missing export",
  );
  check(
    isExportUnavailableError(typed.message, typed.code),
    "service degraded: error lands in the capability-unavailable lane",
  );
  check(
    typed.message.includes("scene_discard_and_switch export not available"),
    "service degraded: message names the missing export",
  );

  const inPlaceError = await captureRejection(sceneDiscardChanges("scene-a"));
  check(
    inPlaceError instanceof DiscardExportUnavailableError,
    "service degraded: discard-in-place rejects typed",
  );
  eq(
    (inPlaceError as DiscardExportUnavailableError).exportName,
    "discard_scene_changes",
    "service degraded: in-place error names its export",
  );
  eq(
    commit.calls,
    [],
    "service degraded: commit never invoked by either discard path",
  );

  // The explicit commit lane (Save semantics) is untouched.
  await sceneSwitchCommit("scene-b");
  eq(commit.calls, ["scene-b"], "service: explicit commit still commits");
}

async function proofServiceWithBinding(): Promise<void> {
  const registry = getEngineBridge();
  const commit = recorder();
  const discardSwitch = recorder();
  const discardInPlace = recorder();
  registry.scene_switch_commit = commit.fn;
  registry.scene_discard_and_switch = discardSwitch.fn;
  registry.discard_scene_changes = discardInPlace.fn;
  __resetEditorGatewayForTests();

  await sceneDiscardAndSwitch("scene-b");
  await sceneDiscardChanges("scene-a");
  eq(discardSwitch.calls, ["scene-b"], "service bound: discard-and-switch");
  eq(discardInPlace.calls, ["scene-a"], "service bound: discard-in-place");
  eq(commit.calls, [], "service bound: commit not invoked by discard");
}

// ── run ────────────────────────────────────────────────────────────────────

async function main(): Promise<void> {
  proofBridgeFactory();
  await proofServiceDegraded();
  await proofServiceWithBinding();
  console.log(`SCENES-DISCARD NODE PROOF: PASS (${assertions} assertions)`);
}

main().catch((error: unknown) => {
  console.error(error);
  process.exit(1);
});
