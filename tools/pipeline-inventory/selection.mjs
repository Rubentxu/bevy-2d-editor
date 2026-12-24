// Impact selection (TASK-244, R11): given changed paths, emit the
// proportional focal test commands instead of the full battery.
// Pyramid levels (see docs/testing/pyramid.md):
//   L0 pure Rust math/model   editor-model
//   L1 Bevy headless runtime  editor-application, editor-bevy, gameplay-runtime, editor-protocol
//   L2 offscreen render       examples-bevy-harness (--ignored suites)
//   L3 Playwright real UX     frontend specs/configs only
// Fallback rule (AC2): any uncertainty — build manifests, lockfile, cargo
// config, pipelines themselves, this tool, unknown paths, or changes
// spanning >2 crates — selects the FULL workspace command. The selector
// only prints the plan; executing the full gate stays a supervisor step.
// Usage: node selection.mjs --files <path>[,<path>...] [--full] [--root <dir>]
import { readdirSync, existsSync } from "node:fs";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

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
    p === "deny.toml"
  );
}

export function planSelection(root, files, { full = false } = {}) {
  const norm = files.map((f) => f.replace(/^\.\//, "")).filter(Boolean);
  const fallback = (reason) => ({
    mode: "full",
    reason,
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
  return { mode: "focal", reason: `${norm.length} changed path(s), ${cratesTouched.size} crate(s)`, steps };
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
  const positional = args.filter((a, i) => !a.startsWith("--") && args[i - 1] !== "--files" && args[i - 1] !== "--root");
  const files = filesFlag ? filesFlag.split(",") : positional;
  const plan = planSelection(root, files, { full: args.includes("--full") });
  console.log(JSON.stringify(plan, null, 2));
}
