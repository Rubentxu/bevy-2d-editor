/**
 * Headless node proof for the discriminated pending-navigation
 * intents (TASK-720, R26 b13). Bundled and run by the shared
 * TASK-403 Node runner (`node tools/pipeline-inventory/node-proofs.mjs`),
 * same harness as `code-file-intent.test.ts`.
 *
 * Why this layer: `useSceneHandlers` is React and this repo has
 * no hook-rendering harness (no vitest). The intent types, their
 * constructors and the gate sequences the hook wires live in
 * `scene-navigation-intent.ts` + `PendingIntentGate` — the exact
 * modules the hook uses — so the race orderings are proven here
 * against the real code with manually settled deferred promises,
 * mirroring `handleSaveAndSwitch` / `handleDiscardAndSwitch` /
 * the after-save and document-guard claims claim-for-claim.
 *
 * Scenarios (AC #1/#2):
 * - atomicity: each constructor packs destination, payload and
 *   generation into one value (sample id, backup bytes by
 *   reference, play mode, document channel + target); the
 *   scene-guard → after-save transfer preserves the payload.
 * - double-click: a second begin during the flight is refused
 *   for save and discard alike; the continuation claims once.
 * - cancel during save/discard: settling the gate mid-flight
 *   makes the late completion claim nothing (no navigation).
 * - new destination / stale reply: offering a newer intent
 *   supersedes the old id — its late claim fails, the new one
 *   resolves; a stale `failSave` cannot resurrect or disturb.
 * - failure re-arms the same intent for retry (dialog stays).
 * - discard claim while a save flight owns the slot is refused.
 */

import { PendingIntentGate } from "./code-file-intent";
import {
  afterSaveImportBackupIntent,
  afterSaveIntentFromSceneGuard,
  afterSavePlayWindowIntent,
  documentGuardIntent,
  importBackupIntent,
  openSampleIntent,
  sceneSwitchIntent,
  type AfterSaveIntent,
  type DocumentGuardIntent,
  type SceneGuardIntent,
} from "./scene-navigation-intent";
import type { ValidatedBackup } from "../services/project-backup";

// ── tiny assertion helpers (same pattern as the other proofs) ───────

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

// ── deferred promise ─────────────────────────────────────────────────

interface Deferred<T> {
  promise: Promise<T>;
  resolve: (v: T) => void;
  reject: (e: unknown) => void;
}

function deferred<T>(): Deferred<T> {
  let resolve!: (v: T) => void;
  let reject!: (e: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

// ── fixtures ─────────────────────────────────────────────────────────

function fakeBackup(label: string): ValidatedBackup {
  return {
    manifest: {
      format: "bevy2d-project-backup",
      version: 1,
      files: [{ path: "project.json", bytes: label.length, sha256: label }],
      codeDraft: null,
      excluded: [],
    },
    files: new Map([["project.json", new TextEncoder().encode(label)]]),
  };
}

/**
 * Mirrors the hook's guard resolution claim-for-claim: begin the
 * single flight, await the (deferred) save/discard work, then
 * claim the continuation for the id captured at begin. Returns
 * the claimed intent, or null when it must not navigate.
 */
async function guardFlow<I extends { intentId: number }>(
  gate: PendingIntentGate<I>,
  flight: Deferred<void>,
): Promise<I | null> {
  const claimed = gate.beginSave();
  if (!claimed) return null;
  try {
    await flight.promise;
  } catch {
    gate.failSave(claimed.intentId);
    return null;
  }
  return gate.claimSaveContinuation(claimed.intentId);
}

// ── AC1: atomic discriminated intents ────────────────────────────────

function proofAtomicIntents(): void {
  const backup = fakeBackup("backup-a");
  const sw = sceneSwitchIntent(7, "scene-b", "Scene A");
  eq(sw.kind, "scene-switch", "atomic: scene-switch kind");
  eq(sw.intentId, 7, "atomic: generation rides the intent");
  check(
    sw.kind === "scene-switch" && sw.sceneId === "scene-b",
    "atomic: destination rides the intent",
  );

  const sample = openSampleIntent(8, "demo-plataformas", "Scene A");
  check(
    sample.kind === "open-sample" &&
      sample.sampleId === "demo-plataformas" &&
      sample.sourceName === "Scene A",
    "atomic: sample destination + source ride the intent",
  );

  const imp = importBackupIntent(9, backup, "Scene A");
  check(
    imp.kind === "import-backup" && imp.backup === backup,
    "atomic: backup payload rides the intent by reference",
  );

  const after = afterSaveIntentFromSceneGuard(10, imp);
  check(
    after.kind === "import-backup" && after.backup === backup,
    "atomic: guard→after-save transfer preserves the payload",
  );
  eq(after.intentId, 10, "atomic: transfer takes the new generation");

  const afterSample = afterSaveIntentFromSceneGuard(11, sample);
  check(
    afterSample.kind === "open-sample" &&
      afterSample.sampleId === "demo-plataformas",
    "atomic: transfer preserves the sample destination",
  );

  const afterPlay = afterSavePlayWindowIntent(12, "project-start");
  check(
    afterPlay.kind === "play-window" && afterPlay.mode === "project-start",
    "atomic: native-window mode rides the after-save intent",
  );

  const doc = documentGuardIntent(13, "code", {
    type: "import-backup",
    backup,
  });
  check(
    doc.channel === "code" &&
      doc.target?.type === "import-backup" &&
      doc.target.backup === backup,
    "atomic: document guard packs channel + target + payload",
  );

  const docNull = documentGuardIntent(14, "asset", null);
  check(
    docNull.channel === "asset" && docNull.target === null,
    "atomic: legacy back-to-scene is channel + null target in one intent",
  );
}

// ── AC2: double-click, cancel-during-flight, supersede, stale ───────

async function proofSceneGuardFlows(): Promise<void> {
  // Happy save: continuation claimed exactly once; a second
  // begin during the flight (double-click) is refused.
  {
    const gate = new PendingIntentGate<SceneGuardIntent>();
    gate.open(sceneSwitchIntent(1, "scene-b", "Scene A"));
    const flight = deferred<void>();
    const flow = guardFlow(gate, flight);
    check(gate.busy, "guard: save flight is busy");
    check(gate.beginSave() === null, "guard: double-click save refused");
    check(gate.claimDiscard() === null, "guard: discard during save refused");
    flight.resolve();
    const claimed = await flow;
    check(
      claimed?.kind === "scene-switch" && claimed.sceneId === "scene-b",
      "guard: save success claims the scene destination once",
    );
    check(gate.intent === null, "guard: claimed intent cleared");
    check(
      gate.claimSaveContinuation(1) === null,
      "guard: continuation cannot be claimed twice",
    );
  }

  // Cancel during the save flight: the late completion claims
  // no navigation.
  {
    const gate = new PendingIntentGate<SceneGuardIntent>();
    gate.open(openSampleIntent(2, "platformer-minimal", "Scene A"));
    const flight = deferred<void>();
    const flow = guardFlow(gate, flight);
    gate.cancel();
    check(gate.intent === null, "guard: cancel settles immediately");
    flight.resolve();
    eq(
      await flow,
      null,
      "guard: save completing after cancel does not navigate",
    );
  }

  // New destination supersedes: the old flight's claim fails,
  // the new intent resolves to its own destination.
  {
    const gate = new PendingIntentGate<SceneGuardIntent>();
    gate.open(sceneSwitchIntent(3, "scene-b", "Scene A"));
    const flightB = deferred<void>();
    const flowB = guardFlow(gate, flightB);
    gate.open(sceneSwitchIntent(4, "scene-c", "Scene A"));
    flightB.resolve();
    eq(
      await flowB,
      null,
      "guard: superseded destination's late reply claims nothing",
    );
    const flightC = deferred<void>();
    const flowC = guardFlow(gate, flightC);
    flightC.resolve();
    const claimedC = await flowC;
    check(
      claimedC?.kind === "scene-switch" && claimedC.sceneId === "scene-c",
      "guard: newest destination resolves after supersede",
    );
  }

  // Failed save re-arms the same intent; a stale failSave after
  // cancel/supersede resurrects nothing.
  {
    const gate = new PendingIntentGate<SceneGuardIntent>();
    gate.open(sceneSwitchIntent(5, "scene-b", "Scene A"));
    const bad = deferred<void>();
    const flowBad = guardFlow(gate, bad);
    bad.reject(new Error("save failed"));
    eq(await flowBad, null, "guard: failed save claims nothing");
    check(
      gate.intent?.intentId === 5 && !gate.busy,
      "guard: failed save re-arms the same intent for retry",
    );
    const good = deferred<void>();
    const flowGood = guardFlow(gate, good);
    gate.cancel();
    gate.failSave(5);
    check(gate.intent === null, "guard: stale failSave resurrects nothing");
    good.resolve();
    eq(await flowGood, null, "guard: cancelled retry does not navigate");
  }
}

// ── AC2/AC3: after-save + document-guard flows ───────────────────────

async function proofAfterSaveAndDocumentFlows(): Promise<void> {
  // Naming-modal double-confirm: second begin refused, one claim.
  {
    const gate = new PendingIntentGate<AfterSaveIntent>();
    const backup = fakeBackup("backup-b");
    gate.open(afterSaveImportBackupIntent(1, backup));
    const flight = deferred<void>();
    const flow = guardFlow(gate, flight);
    eq(gate.beginSave(), null, "after-save: double confirm refused");
    flight.resolve();
    const claimed = await flow;
    check(
      claimed?.kind === "import-backup" && claimed.backup === backup,
      "after-save: import continuation carries its payload once",
    );
  }

  // Naming-modal cancel during the save flight: no continuation.
  {
    const gate = new PendingIntentGate<AfterSaveIntent>();
    gate.open(afterSavePlayWindowIntent(2, "current-scene"));
    const flight = deferred<void>();
    const flow = guardFlow(gate, flight);
    gate.cancel();
    flight.resolve();
    eq(
      await flow,
      null,
      "after-save: cancel during save builds no native package",
    );
  }

  // Document guard: asset save cancel-during-flight blocks the
  // leave; the claimed intent otherwise continues by channel.
  {
    const gate = new PendingIntentGate<DocumentGuardIntent>();
    gate.open(
      documentGuardIntent(3, "asset", { type: "scene", sceneId: "s1" }),
    );
    const flight = deferred<void>();
    const flow = guardFlow(gate, flight);
    gate.cancel();
    flight.resolve();
    eq(
      await flow,
      null,
      "document: asset save completing after cancel does not leave",
    );
    gate.open(documentGuardIntent(4, "code", { type: "mode", mode: "scene" }));
    const flight2 = deferred<void>();
    const flow2 = guardFlow(gate, flight2);
    flight2.resolve();
    const claimed = await flow2;
    check(
      claimed?.channel === "code" && claimed.target?.type === "mode",
      "document: code leave claims channel + target together",
    );
  }

  // Document discard claim succeeds only from pending (the
  // asset-discard path) and settles the intent.
  {
    const gate = new PendingIntentGate<DocumentGuardIntent>();
    gate.open(documentGuardIntent(5, "asset", null));
    const discarded = gate.claimDiscard();
    check(
      discarded?.channel === "asset" && gate.intent === null,
      "document: pending discard claims and settles",
    );
    eq(
      gate.claimDiscard(),
      null,
      "document: second discard claim settles nothing twice",
    );
  }
}

// ── main ─────────────────────────────────────────────────────────────

async function main(): Promise<void> {
  proofAtomicIntents();
  await proofSceneGuardFlows();
  await proofAfterSaveAndDocumentFlows();
  console.log(
    `SCENE-NAVIGATION-INTENT NODE PROOF: PASS (${assertions} assertions)`,
  );
}

main().catch((cause: unknown) => {
  console.error(
    cause instanceof Error ? (cause.stack ?? cause.message) : String(cause),
  );
  process.exit(1);
});
