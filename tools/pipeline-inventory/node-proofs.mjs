// Shared frontend Node-proof runner (TASK-403): bundles frontend/src/**/*.test.ts
// with esbuild and runs them under node. Single tool behind the quick gate
// (profile "quick") and the impact selector (profile "all", discovery).
// Failures are red with cause: child output is inherited, child exit codes are
// preserved, and the temp bundle dir is removed on success and on failure.
// Usage: node tools/pipeline-inventory/node-proofs.mjs --profile <quick|all> [--root <dir>]
import { spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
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

// Returns the process exit code: 0 only when esbuild and every proof passed.
export function runNodeProofs({ root, profile, tmpParent = tmpdir() } = {}) {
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

const isMain = process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1];
if (isMain) {
  const args = process.argv.slice(2);
  const pick = (flag) => {
    const i = args.indexOf(flag);
    return i >= 0 ? args[i + 1] : null;
  };
  const root = resolve(pick("--root") ?? join(fileURLToPath(import.meta.url), "..", "..", ".."));
  const profile = pick("--profile");
  if (!profile) {
    console.error(`node-proofs: --profile required (known: ${Object.keys(PROFILES).join(", ")})`);
    process.exit(1);
  }
  process.exit(runNodeProofs({ root, profile }));
}
