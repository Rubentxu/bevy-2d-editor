#!/usr/bin/env -S node
// Clippy no-new-debt ratchet, per mode/feature-set and per file/lint
// (TASK-736, R26 b49).
//
// Context: no observed pipeline ran Clippy at TASK-736 base, and the
// workspace has a large pre-existing warning baseline plus one
// pre-existing deny-level lint (clippy::never_loop in editor-model).
// A blanket `clippy -D warnings` would fail today for unrelated legacy
// code; disabling Clippy keeps the debt invisible. This ratchet instead
// runs Clippy on the real feature sets and compares the per-file/lint
// findings with a justified baseline:
//
//   - new (file, lint) pair or count above the baselined max => FAIL;
//   - count at/below max => OK (a lower count is reported as shrink and
//     its entry can be removed in the same change; orphans are reported,
//     not fatal — same convention as tools/archcheck-frontend);
//   - baseline entries must carry owner and reason (no TODO), so the
//     debt is explicit and reviewed, never an indiscriminate allow.
//
// Modes cover the real feature/target combinations ("según features"):
//   native   workspace default features, all targets (host target)
//   wasm     the wasm-compiled libraries with default features on
//            wasm32-unknown-unknown (the shipped artifact's graph)
//   no-bevy  editor-application/gameplay-runtime/editor-semantic-cohort
//            with --no-default-features --lib: the pure interpretation
//            profile (cfg(not(feature = "bevy2d")) code) that the
//            unified default workspace build never compiles
//
// The rustc flag `--cap-lints warn` is passed to the workspace crates so
// the pre-existing deny-level lint is reported and counted like any other
// Clippy warning instead of aborting downstream crates. Compile errors
// still exit non-zero and fail the gate before any ratchet verdict.
//
// Non-clippy rustc diagnostics (deprecated/unused_*) are outside this
// ratchet by design: they are compiler warnings, not Clippy lints.
//
// Usage:
//   node tools/archcheck/clippy-ratchet.mjs --mode native --run
//   node tools/archcheck/clippy-ratchet.mjs --mode wasm --run
//   node tools/archcheck/clippy-ratchet.mjs --mode no-bevy --run
//   node tools/archcheck/clippy-ratchet.mjs --mode native --input <cargo-jsonl>
//   node tools/archcheck/clippy-ratchet.mjs --list
import { existsSync, readFileSync } from "node:fs";
import { spawnSync } from "node:child_process";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

export const BASELINE_REL = "tools/archcheck/clippy-ratchet-baseline.json";
export const SCHEMA_VERSION = 1;

// Cargo clippy argv per mode (without --message-format / trailing flags).
// `--locked` keeps the lockfile authoritative; `--cap-lints warn` is
// appended after `--` by buildCommand().
export const MODES = {
  native: {
    description: "workspace default features, all targets (host)",
    packages: "--workspace --all-targets",
    features: "workspace defaults: editor-application=[playtest-execution,bevy-dev], gameplay-runtime=[bevy2d]",
    args: ["--workspace", "--all-targets", "--locked"],
  },
  wasm: {
    description: "wasm-compiled libraries on wasm32-unknown-unknown (default features)",
    packages: "-p editor-wasm -p editor-bevy -p editor-model -p editor-protocol -p editor-application -p gameplay-runtime -p editor-storage-web --lib --target wasm32-unknown-unknown",
    features: "default features for the shipped wasm graph (editor-application=[playtest-execution,bevy-dev], gameplay-runtime=[bevy2d])",
    args: [
      "-p", "editor-wasm",
      "-p", "editor-bevy",
      "-p", "editor-model",
      "-p", "editor-protocol",
      "-p", "editor-application",
      "-p", "gameplay-runtime",
      "-p", "editor-storage-web",
      "--lib",
      "--target", "wasm32-unknown-unknown",
      "--locked",
    ],
  },
  "no-bevy": {
    description: "pure interpretation profile without Bevy (editor-semantic-cohort graph)",
    packages: "-p editor-application -p gameplay-runtime -p editor-semantic-cohort --no-default-features --lib",
    features: "no-default-features: editor-application without playtest-execution/bevy-dev, gameplay-runtime without bevy2d",
    args: [
      "-p", "editor-application",
      "-p", "gameplay-runtime",
      "-p", "editor-semantic-cohort",
      "--no-default-features",
      "--lib",
      "--locked",
    ],
  },
};

export function buildCommand(mode) {
  const cfg = MODES[mode];
  if (!cfg) return null;
  return {
    bin: "bld",
    args: [
      "rust",
      "cargo",
      "clippy",
      ...cfg.args,
      "--message-format=json",
      "--",
      "--cap-lints",
      "warn",
    ],
  };
}

/** Parse cargo clippy --message-format=json lines into {file,lint} counts. */
export function parseCargoJson(raw, root) {
  const normalizedRoot = resolve(root);
  const counts = new Map();
  let total = 0;
  for (const line of String(raw).split(/\r?\n/)) {
    if (!line.trim()) continue;
    let obj;
    try {
      obj = JSON.parse(line);
    } catch {
      continue; // cargo log lines are not JSON; ignore only non-JSON noise
    }
    if (obj.reason !== "compiler-message" || !obj.message) continue;
    const msg = obj.message;
    if (msg.level !== "warning" && msg.level !== "error") continue;
    const code = msg.code?.code;
    if (typeof code !== "string" || !code.startsWith("clippy::")) continue;
    const span = (msg.spans ?? []).find((s) => s.is_primary) ?? (msg.spans ?? [])[0];
    if (!span || !span.file_name) continue;
    let file = span.file_name;
    if (file.startsWith(normalizedRoot + "/") || file.startsWith(normalizedRoot + "\\")) {
      file = file.slice(normalizedRoot.length + 1);
    }
    file = file.split("\\").join("/");
    const key = `${file}|${code}`;
    counts.set(key, (counts.get(key) ?? 0) + 1);
    total += 1;
  }
  return { counts, total };
}

export function loadBaseline(root) {
  const path = join(root, BASELINE_REL);
  if (!existsSync(path)) {
    return { present: false, data: null, parseError: null };
  }
  try {
    return { present: true, data: JSON.parse(readFileSync(path, "utf8")), parseError: null };
  } catch (error) {
    return { present: true, data: null, parseError: String(error?.message ?? error) };
  }
}

export function validateBaseline(data) {
  const problems = [];
  if (!data || typeof data !== "object" || Array.isArray(data)) {
    return ["baseline is not a JSON object"];
  }
  if (data.schema_version !== SCHEMA_VERSION) {
    problems.push(`schema_version must be ${SCHEMA_VERSION}, got ${JSON.stringify(data.schema_version)}`);
  }
  if (!Array.isArray(data.entries)) {
    problems.push("entries must be an array");
    return problems;
  }
  const seen = new Set();
  data.entries.forEach((entry, index) => {
    const where = `entries[${index}]${entry && entry.file ? ` (${entry.mode}:${entry.file}:${entry.lint ?? "?"})` : ""}`;
    if (!entry || typeof entry !== "object") {
      problems.push(`${where}: entry must be an object`);
      return;
    }
    if (typeof entry.mode !== "string" || !Object.hasOwn(MODES, entry.mode)) {
      problems.push(`${where}: mode ${JSON.stringify(entry.mode)} not in ${Object.keys(MODES).join("/")}`);
    }
    if (typeof entry.lint !== "string" || !entry.lint.startsWith("clippy::")) {
      problems.push(`${where}: lint must be a clippy:: lint`);
    }
    if (typeof entry.file !== "string" || entry.file.trim() === "") {
      problems.push(`${where}: missing/empty file`);
    }
    if (!Number.isInteger(entry.max) || entry.max < 1) {
      problems.push(`${where}: max must be a positive integer`);
    }
    for (const field of ["owner", "reason"]) {
      if (typeof entry[field] !== "string" || entry[field].trim() === "") {
        problems.push(`${where}: missing/empty ${field}`);
      } else if (/^TODO$/i.test(entry[field].trim())) {
        problems.push(`${where}: ${field} must not be a TODO placeholder`);
      }
    }
    if (typeof entry.mode === "string" && typeof entry.file === "string" && typeof entry.lint === "string") {
      const key = `${entry.mode}|${entry.file}|${entry.lint}`;
      if (seen.has(key)) problems.push(`${where}: duplicate baseline entry`);
      seen.add(key);
    }
  });
  return problems;
}

/** Ratchet one mode's diagnostics against the baseline entries for that mode. */
export function ratchet(mode, counts, baselineEntries) {
  const entries = (baselineEntries ?? []).filter((e) => e.mode === mode);
  const byKey = new Map(entries.map((e) => [`${e.file}|${e.lint}`, e]));
  const newPairs = [];
  const increased = [];
  const known = [];
  const currentKeys = new Set();
  for (const [key, count] of [...counts.entries()].sort((a, b) => a[0].localeCompare(b[0]))) {
    currentKeys.add(key);
    const entry = byKey.get(key);
    if (!entry) {
      newPairs.push({ key, count });
    } else if (count > entry.max) {
      increased.push({ key, count, max: entry.max, owner: entry.owner });
    } else {
      known.push({ key, count, max: entry.max });
    }
  }
  const orphans = entries.filter((e) => !currentKeys.has(`${e.file}|${e.lint}`));
  return {
    status: newPairs.length === 0 && increased.length === 0 ? "ok" : "violation",
    newPairs,
    increased,
    known,
    orphans,
  };
}

function runClippy(mode, root) {
  const cmd = buildCommand(mode);
  if (!cmd) return { error: `unknown mode ${mode}` };
  const res = spawnSync(cmd.bin, cmd.args, {
    cwd: root,
    encoding: "utf8",
    maxBuffer: 1024 * 1024 * 512,
  });
  if (res.error) return { error: `cannot spawn ${cmd.bin}: ${res.error.message}` };
  if (res.status !== 0) {
    const tail = String(res.stderr ?? "").trim().split("\n").slice(-25).join("\n");
    return {
      error: `cargo clippy failed with exit ${res.status ?? "signal"} (compile error; ratchet not evaluated)\n${tail}`,
      status: res.status,
    };
  }
  return { raw: res.stdout ?? "", stderr: res.stderr ?? "" };
}

function printVerdict(mode, parsed, result, baselineCount) {
  console.log(
    `clippy-ratchet[${mode}]: ${parsed.total} warnings in ${parsed.counts.size} file/lint pairs; ` +
      `baseline=${baselineCount}; known=${result.known.length}; new=${result.newPairs.length}; ` +
      `increased=${result.increased.length}; orphans=${result.orphans.length}`,
  );
  for (const item of result.newPairs) {
    console.log(`  NEW ${item.key} count=${item.count}`);
  }
  for (const item of result.increased) {
    console.log(`  INCREASED ${item.key} count=${item.count} max=${item.max} owner=${item.owner}`);
  }
  for (const entry of result.orphans) {
    console.log(`  ORPHAN (warning absent/shrunk below baseline; remove entry in this change): ${entry.file} ${entry.lint}`);
  }
  console.log(
    result.status === "ok"
      ? `clippy-ratchet[${mode}]: OK (no new Clippy debt)`
      : `clippy-ratchet[${mode}]: FAIL (${result.newPairs.length} new, ${result.increased.length} increased)`,
  );
}

function main(argv) {
  const args = argv.slice(2);
  if (args.includes("--list")) {
    for (const [name, cfg] of Object.entries(MODES)) {
      console.log(`${name}: ${cfg.description} — ${cfg.packages} (${cfg.features})`);
    }
    return 0;
  }
  const pick = (flag) => {
    const i = args.indexOf(flag);
    return i >= 0 ? args[i + 1] : null;
  };
  const mode = pick("--mode");
  const input = pick("--input");
  const rootArg = pick("--root");
  const root = resolve(rootArg ?? join(fileURLToPath(import.meta.url), "..", "..", ".."));
  if (!mode || !Object.hasOwn(MODES, mode)) {
    console.error(`clippy-ratchet: --mode must be one of ${Object.keys(MODES).join(", ")} (got ${JSON.stringify(mode)})`);
    return 2;
  }
  let raw;
  if (input) {
    const path = resolve(input);
    if (!existsSync(path)) {
      console.error(`clippy-ratchet: input file not found: ${input}`);
      return 2;
    }
    raw = readFileSync(path, "utf8");
  } else if (args.includes("--run")) {
    const run = runClippy(mode, root);
    if (run.error) {
      console.error(`clippy-ratchet[${mode}]: ${run.error}`);
      return 1;
    }
    raw = run.raw;
  } else {
    console.error("clippy-ratchet: pass --run or --input <cargo-jsonl>");
    return 2;
  }
  const baseline = loadBaseline(root);
  const problems = [];
  let data = baseline.data;
  if (!baseline.present) {
    problems.push(`baseline missing: ${BASELINE_REL}`);
    data = { schema_version: SCHEMA_VERSION, entries: [] };
  } else if (baseline.parseError) {
    problems.push(`baseline unparseable: ${baseline.parseError}`);
    data = { schema_version: SCHEMA_VERSION, entries: [] };
  }
  problems.push(...validateBaseline(data));
  const entries = Array.isArray(data.entries) ? data.entries : [];
  const parsed = parseCargoJson(raw, root);
  const result = ratchet(mode, parsed.counts, entries);
  printVerdict(mode, parsed, result, entries.filter((e) => e.mode === mode).length);
  if (problems.length > 0) {
    for (const p of problems) console.log(`  BASELINE PROBLEM: ${p}`);
  }
  return problems.length > 0 || result.status !== "ok" ? 1 : 0;
}

const isEntry =
  typeof process.argv[1] === "string" && resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (isEntry) {
  process.exit(main(process.argv));
}
