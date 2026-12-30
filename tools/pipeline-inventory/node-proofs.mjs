// Shared frontend Node-proof runner (TASK-403): bundles frontend/src/**/*.test.ts
// with esbuild and runs them under node. Single tool behind the quick gate
// (profile "quick") and the impact selector (profile "all", discovery).
// Failures are red with cause: child output is inherited, child exit codes are
// preserved, and the temp bundle dir is removed on success and on failure.
// Proof execution is one node process per proof file; concurrency is
// configurable (1 or 2, TASK-679) via --concurrency or NODE_PROOFS_CONCURRENCY
// and defaults to the conservative sequential 1. With 2, child output is
// captured and replayed in profile order (stable report), no new proof is
// launched after a failure, and the first failing proof in profile order
// sets the exit code. Profiles are unaffected by the concurrency setting.
// Usage: node tools/pipeline-inventory/node-proofs.mjs --profile <quick|all> [--root <dir>] [--concurrency <1|2>]
import { spawn, spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, realpathSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, dirname, join, relative, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { listFiles } from "./spec-coverage.mjs";

// Explicit profiles: "quick" pins the gate proofs; "all" discovers on disk.
export const PROFILES = {
  quick: [
    "frontend/src/services/webmcp-adapter.test.ts",
    "frontend/src/hooks/useDockPrefs.migration.test.ts",
    "frontend/src/services/bridge-call.test.ts",
    "frontend/src/hooks/scene-state-controller.test.ts",
    "frontend/src/hooks/scene-assets-controller.test.ts",
    "frontend/src/hooks/code-file-list-controller.test.ts",
    // TASK-489: R9+R10 wave proofs (TASK-474 multiSelectProjection,
    // TASK-485 logic-binding-command) pinned into quick: measured
    // wall quick(8 proofs) 0.55 s vs quick(6) 0.46 s on this machine
    // (node-proofs.mjs runs; +~0.1 s, inside the quick budget top of
    // 30 s / TASK-295 objective <=15 s warm). --profile all still
    // discovers every proof on disk for focal selection plans.
    "frontend/src/hooks/multiSelectProjection.test.ts",
    "frontend/src/hooks/logic-binding-command.test.ts",
    // TASK-503: R11 wave proofs (TASK-492 code-file-intent,
    // TASK-493 scene-list-reconciliation) pinned into quick: they
    // were discoverable only via --profile all, which no pipeline
    // invokes, so they read as orphans. Measured wall quick(8)
    // 0.61 s before vs quick(10) 0.69-0.71 s after on this machine
    // (+~0.1 s, inside the quick budget top of 30 s).
    "frontend/src/hooks/code-file-intent.test.ts",
    "frontend/src/hooks/scene-list-reconciliation.test.ts",
    // TASK-550: pure toast dedupe window/expiry matrix + the
    // code save/discard confirmation wording.
    "frontend/src/hooks/toast-feedback.test.ts",
    // TASK-523: project backup zip/manifest/validation/restore contract.
    "frontend/src/services/project-backup.test.ts",
    // TASK-540: field validation on commit (inline feedback matrix);
    // pinned by TASK-554 — committed in bb6e14d but never pinned, so
    // it read as the last node orphan. Quick wall measured in
    // TASK-554 (see budget-baseline.json method).
    "frontend/src/components/fieldValidation.test.ts",
    // TASK-570: Add Component picker catalog (game.* kit ordering,
    // search by id/purpose, name-marker hint) pure proof.
    "frontend/src/components/addComponentCatalog.test.ts",
    // TASK-592: R16 handoff proofs pinned into quick (TASK-489/503
    // pattern): play-window-handoff (TASK-581, consent dialog /
    // package-only overlay vs OPFS / save-first revision) and
    // build-export-handoff (TASK-586, selector → package → dialog
    // commands); both were discoverable only via --profile all,
    // which no pipeline invokes, so they read as node orphans.
    // Both PASS headless in the --profile all run (29 and 47
    // assertions); quick wall measured in TASK-592 (see
    // budget-baseline.json method).
    "frontend/src/services/play-window-handoff.test.ts",
    "frontend/src/services/build-export-handoff.test.ts",
    // TASK-641: HTTP host executor proof (TASK-639 wire contract
    // over real loopback sockets) pinned into quick so the
    // executor regression-runs with the fingerprint parity proof
    // in build-export-handoff above.
    "frontend/src/services/webmcp-host-build.test.ts",
    // TASK-628: runtime host executor proof (same sidecar wire
    // contract, /v1/runtime/dispatch) pinned into quick for the
    // same reason; declared stub sidecar, real executor+sockets.
    "frontend/src/services/webmcp-runtime-host.test.ts",
    // TASK-675: useProblems hook proof and validation-center service
    // proof pinned into quick (same criterion as the pins above: they
    // were discoverable only via --profile all, which no pipeline
    // invokes, so they read as node orphans in the contracts gate).
    "frontend/src/hooks/useProblems.test.ts",
    "frontend/src/services/validation-center.test.ts",
    // TASK-721: shared session/revision diagnostics observation proof
    // (single-flight, event/revision invalidation, stale-on-error,
    // mount/unmount cleanup, fixed-scenario before/after measurement).
    "frontend/src/services/diagnostics-observation.test.ts",
    // TASK-692: build-export dialog controller proof pinned into
    // quick (same criterion as the pins above: discoverable only via
    // --profile all, which no pipeline invokes, so it read as the
    // last node orphan in the contracts gate).
    "frontend/src/hooks/build-export-dialog-controller.test.ts",
    // TASK-697: scenes discard bridge/service proof (degraded fixture:
    // missing discard export rejects typed, commit never invoked).
    "frontend/src/services/scenes-discard.test.ts",
    // TASK-720: discriminated pending-navigation intents + gate
    // flows (double-click, cancel-during-save, supersede/stale)
    // for the scene/after-save/document guards.
    "frontend/src/hooks/scene-navigation-intent.test.ts",
    // TASK-722: shared session-scoped asset-file catalog + OPFS byte
    // reads (single-flight, event/session invalidation, stale-on-error,
    // listener release, fixed-scenario before/after measurement).
    "frontend/src/services/asset-files-store.test.ts",
    // TASK-733: document lifecycle / project backup / play-window
    // controller proofs pinned into quick (same criterion as the
    // pins above: the extracted per-workflow controllers must
    // regression-run in the quick gate, not only under --profile all).
    "frontend/src/hooks/document-lifecycle-controller.test.ts",
    "frontend/src/hooks/project-backup-controller.test.ts",
    "frontend/src/hooks/play-window-controller.test.ts",
    // TASK-737: entity-actions / asset-entity-actions /
    // panel-composition controller proofs pinned into quick (same
    // criterion as the pins above: the extracted per-workflow
    // controllers must regression-run in the quick gate, not only
    // under --profile all). Full quick wall re-measured in TASK-737.
    "frontend/src/hooks/scene-entity-actions-controller.test.ts",
    "frontend/src/hooks/asset-entity-actions-controller.test.ts",
    "frontend/src/hooks/panel-composition-controller.test.ts",
    // TASK-699: bound override-revert undo proof (attributed undo,
    // binding-missing/conflict refusals) pinned into quick by
    // TASK-746 (same criterion as the pins above: it was
    // discoverable only via --profile all, which no pipeline
    // invokes, so it read as a node orphan in the budget check).
    "frontend/src/services/override-revert-undo.test.ts",
    // TASK-759: editor-command availability reasons (palette
    // requirement wording in parity with isAvailable) pinned into
    // quick (same criterion as the pins above).
    "frontend/src/commands/editorCommands.availability.test.ts",
    // TASK-783: canvas pick/drag composed-transform proof (ancestor
    // T·R·S affine composition + world→own drag inversion parity
    // with entity.get/component.set_field; degenerate-parent and
    // cycle lanes) pinned into quick (same criterion as the pins
    // above: discoverable only via --profile all otherwise).
    "frontend/src/components/CanvasEntityDrag.test.ts",
    // TASK-786: applied-effect confirmation against an independent
    // read (change_set preview/apply contrast) pinned into quick
    // (same criterion as the pins above).
    "frontend/src/services/changeset-verification.test.ts",
    // TASK-793: capability consultation (generated catalog ==
    // golden v4 recompute; published/session/last-effect axes)
    // pinned into quick (same criterion as the pins above).
    "frontend/src/services/capability-consultation.test.ts",
    // TASK-790: studio-cost percentile/attribution/residual-ledger
    // proof pinned into quick (same criterion as the pins above:
    // discoverable only via --profile all otherwise).
    "frontend/src/services/studio-cost.test.ts",
  ],
  all: null,
};

export function discoverNodeProofs(root) {
  const srcDir = join(root, "frontend", "src");
  if (!existsSync(srcDir)) return [];
  return listFiles(srcDir, ".test.ts").map((f) => `frontend/src/${f}`);
}

// Resolved repo-relative proof entries for a profile; null when unknown.
export function profileProofs(profile, root) {
  if (!Object.hasOwn(PROFILES, profile)) return null;
  const pinned = PROFILES[profile];
  return pinned ? [...pinned] : discoverNodeProofs(root);
}

export function nodeProofCommand(profile) {
  return `node tools/pipeline-inventory/node-proofs.mjs --profile ${profile}`;
}

function commonDir(paths) {
  let common = dirname(paths[0]).split(sep);
  for (const p of paths.slice(1)) {
    const dir = dirname(p).split(sep);
    let i = 0;
    while (i < common.length && i < dir.length && common[i] === dir[i]) i += 1;
    common = common.slice(0, i);
  }
  return common.join(sep);
}

function bundledOutput(outDir, entriesAbs, entryAbs) {
  const rel = relative(commonDir(entriesAbs), entryAbs).replace(/\.ts$/, ".js");
  const expected = join(outDir, rel);
  if (existsSync(expected)) return expected;
  return join(outDir, basename(entryAbs).replace(/\.ts$/, ".js"));
}

export const DEFAULT_CONCURRENCY = 1;
export const MAX_CONCURRENCY = 2;
export const CONCURRENCY_ENV = "NODE_PROOFS_CONCURRENCY";

// TASK-679: explicit option beats env beats the conservative default (1,
// sequential). Only 1 or 2 are accepted; anything else resolves to null so
// the caller fails red with cause instead of silently picking a value.
export function resolveConcurrency(value) {
  const raw = value ?? process.env[CONCURRENCY_ENV];
  if (raw === undefined || raw === "") return DEFAULT_CONCURRENCY;
  const n = typeof raw === "number" ? raw : Number(raw);
  return n === 1 || n === 2 ? n : null;
}

function runProofCaptured(file, cwd) {
  return new Promise((resolvePromise) => {
    const child = spawn(process.execPath, [file], { cwd, stdio: ["ignore", "pipe", "pipe"] });
    let stdout = "";
    let stderr = "";
    let error = null;
    child.stdout.setEncoding("utf8");
    child.stderr.setEncoding("utf8");
    child.stdout.on("data", (d) => { stdout += d; });
    child.stderr.on("data", (d) => { stderr += d; });
    child.on("error", (e) => { error = e; });
    child.on("close", (status, signal) => resolvePromise({ status, signal, error, stdout, stderr }));
  });
}

// Bounded pool (limit 2): at most `limit` proof processes run at once, one
// process per proof file. After any failure no new proof is launched (the
// in-flight sibling finishes), captured output is replayed in profile
// order, and the first failure in profile order sets the exit code.
async function runProofsConcurrent(jobs, limit, root) {
  const results = new Array(jobs.length);
  let next = 0;
  let failed = false;
  async function worker() {
    while (!failed) {
      const i = next;
      next += 1;
      if (i >= jobs.length) return;
      const r = await runProofCaptured(jobs[i].out, root);
      results[i] = r;
      if (r.error || r.status !== 0) failed = true;
    }
  }
  await Promise.all(Array.from({ length: Math.min(limit, jobs.length) }, worker));
  for (let i = 0; i < jobs.length; i += 1) {
    const r = results[i];
    if (!r) continue;
    if (r.stdout) process.stdout.write(r.stdout);
    if (r.stderr) process.stderr.write(r.stderr);
  }
  for (let i = 0; i < jobs.length; i += 1) {
    const r = results[i];
    if (!r) continue;
    if (r.error) {
      console.error(`node-proofs: cannot run proof ${jobs[i].proof} (${r.error.message})`);
      return 1;
    }
    if (r.status !== 0) {
      console.error(`node-proofs: proof failed: ${jobs[i].proof} (exit ${r.status ?? "signal"})`);
      return r.status ?? 1;
    }
  }
  return 0;
}

// Returns the process exit code: 0 only when esbuild and every proof passed.
export async function runNodeProofs({ root, profile, tmpParent = tmpdir(), concurrency } = {}) {
  const resolvedConcurrency = resolveConcurrency(concurrency);
  if (resolvedConcurrency === null) {
    console.error(`node-proofs: invalid concurrency '${concurrency ?? process.env[CONCURRENCY_ENV]}' (expected 1 or 2)`);
    return 1;
  }
  const proofs = profileProofs(profile, root);
  if (!proofs) {
    console.error(`node-proofs: unknown profile '${profile}' (known: ${Object.keys(PROFILES).join(", ")})`);
    return 1;
  }
  if (proofs.length === 0) {
    console.error(`node-proofs: profile '${profile}' resolved to no frontend node proofs under ${join(root, "frontend", "src")}`);
    return 1;
  }
  const missing = proofs.filter((f) => !existsSync(join(root, f)));
  if (missing.length > 0) {
    console.error(`node-proofs: profile '${profile}' proof(s) missing on disk: ${missing.join(", ")}`);
    return 1;
  }
  const esbuild = join(root, "frontend", "node_modules", ".bin", "esbuild");
  if (!existsSync(esbuild)) {
    console.error(`node-proofs: esbuild binary missing at ${esbuild} (run npm ci in frontend/)`);
    return 1;
  }
  const outDir = mkdtempSync(join(tmpParent, "node-proofs-"));
  try {
    const bundle = spawnSync(
      esbuild,
      [
        ...proofs,
        "--bundle",
        "--platform=node",
        "--format=cjs",
        `--outdir=${outDir}`,
        "--define:import.meta.env.DEV=false",
        "--external:./wasm/editor_application.js",
      ],
      { cwd: root, stdio: "inherit" },
    );
    if (bundle.error) {
      console.error(`node-proofs: cannot run esbuild (${bundle.error.message})`);
      return 1;
    }
    if (bundle.status !== 0) {
      console.error(`node-proofs: esbuild failed for profile '${profile}' (exit ${bundle.status ?? "signal"}); proofs not run`);
      return bundle.status ?? 1;
    }
    const entriesAbs = proofs.map((f) => join(root, f));
    if (resolvedConcurrency === 2) {
      const jobs = [];
      for (let i = 0; i < proofs.length; i += 1) {
        const out = bundledOutput(outDir, entriesAbs, entriesAbs[i]);
        if (!existsSync(out)) {
          console.error(`node-proofs: bundled output missing for ${proofs[i]} (expected ${out}); esbuild outdir layout changed?`);
          return 1;
        }
        jobs.push({ proof: proofs[i], out });
      }
      return await runProofsConcurrent(jobs, resolvedConcurrency, root);
    }
    for (let i = 0; i < proofs.length; i += 1) {
      const out = bundledOutput(outDir, entriesAbs, entriesAbs[i]);
      if (!existsSync(out)) {
        console.error(`node-proofs: bundled output missing for ${proofs[i]} (expected ${out}); esbuild outdir layout changed?`);
        return 1;
      }
      const run = spawnSync(process.execPath, [out], { cwd: root, stdio: "inherit" });
      if (run.error) {
        console.error(`node-proofs: cannot run proof ${proofs[i]} (${run.error.message})`);
        return 1;
      }
      if (run.status !== 0) {
        console.error(`node-proofs: proof failed: ${proofs[i]} (exit ${run.status ?? "signal"})`);
        return run.status ?? 1;
      }
    }
    return 0;
  } finally {
    rmSync(outDir, { recursive: true, force: true });
  }
}

// TASK-695: entrypoint detection must follow symlinks. Node resolves the
// main module to its real path in import.meta.url but keeps process.argv[1]
// as invoked, so a direct string compare misses a symlinked launch and the
// runner silently exited 0 without executing anything (invalid or missing
// profile included). Compare real paths on both sides instead.
export function isEntrypointMain(entryPath, moduleUrl) {
  if (!entryPath) return false;
  try {
    return realpathSync(resolve(entryPath)) === realpathSync(fileURLToPath(moduleUrl));
  } catch {
    return false;
  }
}

function moduleRealPath() {
  try {
    return realpathSync(fileURLToPath(import.meta.url));
  } catch {
    return fileURLToPath(import.meta.url);
  }
}

const isMain = isEntrypointMain(process.argv[1], import.meta.url);
if (isMain) {
  const args = process.argv.slice(2);
  const pick = (flag) => {
    const i = args.indexOf(flag);
    return i >= 0 ? args[i + 1] : null;
  };
  const root = resolve(pick("--root") ?? join(moduleRealPath(), "..", "..", ".."));
  const profile = pick("--profile");
  if (!profile) {
    console.error(`node-proofs: --profile required (known: ${Object.keys(PROFILES).join(", ")})`);
    process.exit(1);
  }
  process.exit(await runNodeProofs({ root, profile, concurrency: pick("--concurrency") ?? undefined }));
}
