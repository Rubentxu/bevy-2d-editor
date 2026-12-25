// Impact selection (TASK-244, R11; TASK-399 proportional by verifiable
// impact): given changed paths, emit the proportional focal test commands
// instead of the full battery.
// Pyramid levels (see docs/testing/pyramid.md):
//   L0 pure Rust math/model   editor-model
//   L1 Bevy headless runtime  editor-application, editor-bevy, gameplay-runtime, editor-protocol
//   L2 offscreen render       examples-bevy-harness (--ignored suites)
//   L3 Playwright real UX     frontend specs/configs only
// Verifiable impact (TASK-399), derived from on-disk evidence, never
// guessed: Gallery manifests select the gallery_corpus target (it derives
// its fixtures from gallery/*.gallery.json); frontend node proofs
// (frontend/src/**/*.test.ts) are bundled+executed like the quick gate
// does; a crate src change adds a `--lib` compile witness for every
// direct path-dependence (crates/*/Cargo.toml `path = "../<crate>"`), on
// top of the curated dependent witnesses below.
// Fallback rule (AC2): any uncertainty — build manifests, lockfile, cargo
// config, pipelines themselves, this tool, the receipt tooling
// (tools/pipeline-receipts), build scripts/benches/examples dirs,
// frontend manifests/configs, gate scripts (scripts/), unknown paths, or
// changes spanning >2 crates — selects the FULL workspace command and
// never leaks focal steps accrued earlier in the same plan. The selector
// only prints the plan; executing the full gate stays a supervisor step.
// Receipt reuse (TASK-390 identity; TASK-402 shared contract): with
// caller-supplied head+treeKey (tools/pipeline-receipts/tree-key.sh; the
// fingerprint is never recomputed here) the plan reports the quick
// receipt state — valid / stale / incomplete / absent / unparseable /
// not_checked — using the single validation contract in
// tools/pipeline-receipts/receipt-contract.mjs (also behind
// check-quick-receipt.mjs and record-receipt.sh). The status is
// informational: it never removes a step, so mandatory gates stay intact.
// Usage: node selection.mjs --files <path>[,<path>...] [--full] [--root <dir>]
//        [--receipt-head <sha> --receipt-tree <key>]
import { readdirSync, readFileSync, existsSync } from "node:fs";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { listFiles } from "./spec-coverage.mjs";
import { readReceipt, receiptProblems } from "../pipeline-receipts/receipt-contract.mjs";

const CARGO = "CARGO_TARGET_DIR=$PWD/target bld rust cargo test";
const FULL_COMMAND = `${CARGO} --workspace --all-targets --locked`;
const INVENTORY_COMMAND = "node tools/pipeline-inventory/inventory.mjs";

// Crate dependency fan-out for src changes (path deps in Cargo.toml files).
// editor-model feeds every adapter; a model change must re-run the
// differential witnesses that compare pure FK/service state headlessly.
const DEPENDENT_WITNESSES = {
  "editor-model": [
    { level: "L1", command: `${CARGO} -p editor-application --test rig_parity --locked`, reason: "model dependent: rig differential parity" },
    { level: "L1", command: `${CARGO} -p editor-bevy --test rig_runtime --locked`, reason: "model dependent: Bevy headless FK witness" },
  ],
  "gameplay-runtime": [
    { level: "L1", command: `${CARGO} -p editor-application --test differential_contract --locked`, reason: "runtime dependent: differential contract" },
  ],
};

export function crateTestTargets(root, crate) {
  const testsPath = join(root, "crates", crate, "tests");
  if (!existsSync(testsPath)) return [];
  return readdirSync(testsPath)
    .filter((n) => n.endsWith(".rs") && n !== "mod.rs")
    .map((n) => n.replace(/\.rs$/, ""))
    .sort();
}

function isFallbackPath(p) {
  return (
    p === "Cargo.lock" ||
    p.endsWith("/Cargo.toml") ||
    p === "Cargo.toml" ||
    p.startsWith(".cargo/") ||
    p.startsWith("pipelines/") ||
    p.startsWith("tools/pipeline-inventory/") ||
    // TASK-399: the receipt identity machinery underpins the gates
    // themselves; a focal inventory step cannot witness it.
    p.startsWith("tools/pipeline-receipts/") ||
    p === "deny.toml"
  );
}

// TASK-399: direct dependents derived from Cargo.toml path deps — the
// verifiable reverse edge of `path = "../<crate>"` lines. A src change
// in a crate must at least prove its direct dependents still compile
// and pass their lib tests; curated behavioral witnesses above cover
// the named cross-crate contracts on top.
export function reverseDependents(root) {
  const cratesDir = join(root, "crates");
  const byCrate = new Map();
  if (!existsSync(cratesDir)) return byCrate;
  for (const entry of readdirSync(cratesDir, { withFileTypes: true })) {
    if (!entry.isDirectory()) continue;
    const manifest = join(cratesDir, entry.name, "Cargo.toml");
    if (!existsSync(manifest)) continue;
    for (const line of readFileSync(manifest, "utf8").split("\n")) {
      const m = line.match(/^\s*[\w-]+\s*=.*path\s*=\s*"\.\.\/([\w-]+)"/);
      if (!m) continue;
      if (!byCrate.has(m[1])) byCrate.set(m[1], new Set());
      byCrate.get(m[1]).add(entry.name);
    }
  }
  return byCrate;
}

// TASK-399: frontend node proofs (TASK-331) bundled+executed exactly as
// the quick gate's frontend-node-tests stage does (same esbuild flags);
// the file list derives from disk so a proof is never typechecked-only.
function nodeProofStep(root) {
  const srcDir = join(root, "frontend", "src");
  if (!existsSync(srcDir)) return null;
  const proofs = listFiles(srcDir, ".test.ts");
  if (proofs.length === 0) return null;
  const run = proofs.map((f) => `node "$OUT/${f.replace(/\.ts$/, ".js")}"`).join(" && ");
  // Repo-root relative entries, exactly as the quick gate invokes them:
  // the webmcp proof resolves crates/... paths from the process cwd.
  // esbuild mirrors the common ancestor (frontend/src) into $OUT.
  const entries = proofs.map((f) => `frontend/src/${f}`).join(" ");
  const command =
    `OUT=$(mktemp -d) && frontend/node_modules/.bin/esbuild ${entries} ` +
    `--bundle --platform=node --format=cjs --outdir="$OUT" ` +
    `--define:import.meta.env.DEV=false --external:./wasm/editor_application.js && ${run} && rm -rf "$OUT"`;
  return { level: "L1", command, reason: `frontend node proofs changed/present: ${proofs.join(", ")}` };
}

// TASK-399 receipt state over the TASK-402 shared contract
// (tools/pipeline-receipts/receipt-contract.mjs). Informational only:
// capture/parse failures map to unparseable, never to valid.
const QUICK_CHECKS = ["inventory", "pipelines-validate", "frontend-node-tests", "editor-model-lib"];
export function quickReceiptStatus(root, { head = null, treeKey = null } = {}) {
  if (!head || !treeKey) {
    return {
      status: "not_checked",
      detail: "caller-supplied --receipt-head/--receipt-tree required (tools/pipeline-receipts/tree-key.sh); never recomputed here",
    };
  }
  const receiptPath = join(root, "target", "pipeline-receipts", "quick.json");
  if (!existsSync(receiptPath)) return { status: "absent", detail: `no quick receipt at target/pipeline-receipts/quick.json` };
  const { receipt: r, problem } = readReceipt(receiptPath);
  if (problem) return { status: "unparseable", detail: `cannot parse ${receiptPath}` };
  const problems = receiptProblems(r, {
    head,
    treeKey,
    source: "pipelines/ci/quick.pipeline.kts",
    requiredChecks: QUICK_CHECKS,
  });
  if (problems.length === 0) {
    return { status: "valid", detail: "head+treeKey+source+checks match; plan steps unchanged (mandatory gates stay intact)" };
  }
  if (problems.some((p) => p.code === "not-object")) {
    return { status: "unparseable", detail: "receipt is not a JSON object" };
  }
  if (problems.some((p) => p.code === "head" || p.code === "treeKey" || p.code === "source")) {
    return { status: "stale", detail: problems[0].message };
  }
  const missing = problems.filter((p) => p.code === "checks").map((p) => p.message.replace('checks[] lacks required check "', "").replace('"', ""));
  return { status: "incomplete", detail: `checks[] lacks: ${missing.join(", ")}` };
}

export function planSelection(root, files, { full = false, head = null, treeKey = null } = {}) {
  const receipt = quickReceiptStatus(root, { head, treeKey });
  const norm = files.map((f) => f.replace(/^\.\//, "")).filter(Boolean);
  const fallback = (reason) => ({
    mode: "full",
    reason,
    receipt,
    steps: [
      { level: "FULL", command: FULL_COMMAND, reason },
      { level: "L0", command: INVENTORY_COMMAND, reason: "suite inventory accompanies every selection" },
    ],
  });
  if (full) return fallback("--full requested");
  if (norm.length === 0) return fallback("no changed files supplied; uncertainty falls back to full");

  const steps = [];
  const seen = new Set();
  const push = (level, command, reason) => {
    const key = command;
    if (seen.has(key)) return;
    seen.add(key);
    steps.push({ level, command, reason });
  };
  const cratesTouched = new Set();
  const dependents = reverseDependents(root);

  for (const p of norm) {
    if (isFallbackPath(p)) return fallback(`build/pipeline manifest changed: ${p}`);
    const crateMatch = p.match(/^crates\/([\w-]+)\/(src|tests)\/(.+)$/);
    if (crateMatch) {
      const [, crate, kind, rest] = crateMatch;
      cratesTouched.add(crate);
      if (!existsSync(join(root, "crates", crate))) return fallback(`unknown crate path: ${p}`);
      if (kind === "tests") {
        const target = rest.replace(/\.rs$/, "").split("/").pop();
        if (rest.startsWith("support/")) {
          for (const t of crateTestTargets(root, crate))
            push("L1", `${CARGO} -p ${crate} --test ${t} --locked`, `shared test support changed: ${p}`);
        } else {
          const level = crate === "editor-model" ? "L0" : "L1";
          push(level, `${CARGO} -p ${crate} --test ${target} --locked`, `test file changed: ${p}`);
        }
      } else {
        const level = crate === "editor-model" ? "L0" : "L1";
        push(level, `${CARGO} -p ${crate} --lib --locked`, `src changed: ${p}`);
        for (const t of crateTestTargets(root, crate))
          push(level, `${CARGO} -p ${crate} --test ${t} --locked`, `src changed in ${crate}: ${p}`);
        for (const w of DEPENDENT_WITNESSES[crate] ?? []) push(w.level, w.command, w.reason);
        for (const dep of [...(dependents.get(crate) ?? [])].sort()) {
          if (dep === crate) continue;
          push("L1", `${CARGO} -p ${dep} --lib --locked`, `dependent compile witness: ${dep} path-depends on ${crate} (crates/${dep}/Cargo.toml)`);
        }
        if (crate === "examples-bevy-harness")
          push("L2", `${CARGO} -p examples-bevy-harness --test offscreen_render --locked -- --ignored`, "harness src changed: offscreen witness is ignored-gated");
      }
      continue;
    }
    if (p.startsWith("frontend/tests/") && p.endsWith(".spec.ts")) {
      push("L3", `cd frontend && npx playwright test ${p.slice("frontend/".length)}`, `Playwright spec changed: ${p} (UX-real level only)`);
      continue;
    }
    if (p.startsWith("frontend/src/")) {
      push("L3", "cd frontend && npx tsc --noEmit && npm run lint", `frontend src changed: ${p}`);
      // TASK-399: node proofs exercise src modules headlessly; typecheck
      // alone never executes them. The bundle mirrors the quick gate.
      const proof = nodeProofStep(root);
      if (proof) push(proof.level, proof.command, `${proof.reason} (src changed: ${p})`);
      continue;
    }
    if (p.startsWith("gallery/") && p.endsWith(".gallery.json")) {
      // TASK-399: the corpus target derives fixtures from the manifests
      // on disk (TASK-272); without the target the impact is unverifiable.
      if (!existsSync(join(root, "crates", "editor-application", "tests", "gallery_corpus.rs")))
        return fallback(`gallery corpus target missing; cannot verify impact: ${p}`);
      push("L1", `${CARGO} -p editor-application --test gallery_corpus --locked`, `gallery manifest changed: ${p} (corpus derives fixtures from disk)`);
      continue;
    }
    if (p.startsWith("tools/")) {
      const tool = p.split("/")[1];
      if (tool === "wasm-build") push("L1", "node --test tools/wasm-build/wasm-build.test.mjs", `tool tests changed: ${p}`);
      else if (existsSync(join(root, "tools", tool, "package.json")))
        push("L1", `cd tools/${tool} && npm test`, `tool tests changed: ${p}`);
      else push("L1", INVENTORY_COMMAND, `tool path without own suite: ${p}`);
      continue;
    }
    if (p.endsWith(".md") || p.startsWith("docs/")) {
      push("L0", INVENTORY_COMMAND, `docs changed: ${p} (inventory re-check only, no product suites)`);
      continue;
    }
    return fallback(`unknown path kind (uncertainty): ${p}`);
  }

  if (cratesTouched.size > 2) return fallback(`changes span ${cratesTouched.size} crates; uncertainty falls back to full`);
  push("L0", INVENTORY_COMMAND, "suite inventory accompanies every selection");
  steps.sort((a, b) => a.level.localeCompare(b.level) || a.command.localeCompare(b.command));
  return { mode: "focal", reason: `${norm.length} changed path(s), ${cratesTouched.size} crate(s)`, receipt, steps };
}

const isMain = process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1];
if (isMain) {
  const args = process.argv.slice(2);
  const pick = (flag) => {
    const i = args.indexOf(flag);
    return i >= 0 ? args[i + 1] : null;
  };
  const root = resolve(pick("--root") ?? join(fileURLToPath(import.meta.url), "..", "..", ".."));
  const filesFlag = pick("--files");
  const valueFlags = ["--files", "--root", "--receipt-head", "--receipt-tree"];
  const positional = args.filter((a, i) => !a.startsWith("--") && !valueFlags.includes(args[i - 1] ?? ""));
  const files = filesFlag ? filesFlag.split(",") : positional;
  const plan = planSelection(root, files, {
    full: args.includes("--full"),
    head: pick("--receipt-head"),
    treeKey: pick("--receipt-tree"),
  });
  console.log(JSON.stringify(plan, null, 2));
}
