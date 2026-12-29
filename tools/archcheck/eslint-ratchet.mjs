#!/usr/bin/env -S node
// ESLint no-new-debt ratchet per file/rule (TASK-736, R26 b49).
//
// At TASK-736 base frontend/.eslintrc.cjs disabled four real quality
// rules globally (no-explicit-any, no-unused-vars, exhaustive-deps,
// no-unescaped-entities), so `npm run lint` could not see that debt.
// Turning them on unconditionally would fail immediately on 282
// pre-existing violations. This ratchet activates all four rules (the
// config sets them to error and this runner also passes --rule overrides
// so a config regression cannot hide them) and enforces a per-file/rule
// baseline:
//
//   - a new (file, rule) pair or a count above the baselined max FAILS;
//   - equal or lower counts pass; lower/absent pairs are reported as
//     orphans that can be removed in the same change (archcheck-frontend
//     convention);
//   - inline eslint-disable directives that name one of the ratchet
//     rules (or a blanket eslint-disable that would silence all of them)
//     are counted as their own file/rule debt (`disable:<rule>`), so new
//     `any` cannot be smuggled in behind an eslint-disable comment;
//   - every baseline entry must carry owner and reason (no TODO), so the
//     remaining debt is explicit and justified, not indiscriminate any.
//
// frontend/package.json `lint` runs this checker; the pipeline
// frontend-static-gates stage therefore enforces it in Contracts and Full.
//
// Usage:
//   node tools/archcheck/eslint-ratchet.mjs [--root <repo>]
//   node tools/archcheck/eslint-ratchet.mjs --input <eslint-json-file>
//   node tools/archcheck/eslint-ratchet.mjs --seed   # rewrite baseline (review the diff)
import { existsSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { spawnSync } from "node:child_process";
import { dirname, join, relative, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";

export const BASELINE_REL = "tools/archcheck/eslint-ratchet-baseline.json";
export const SCHEMA_VERSION = 1;

// frontend/src/wasm/ is generated output from wasm-pack/wasm-bindgen (its
// headers carry a blanket /* eslint-disable */). It is gitignored and
// eslint-ignored (.eslintignore), so it must never count as ratchet debt
// (TASK-753).
export const GENERATED_WASM_DIR = "frontend/src/wasm";

export function isGeneratedWasmFile(file) {
  const normalized = file.split("\\").join("/");
  return normalized === GENERATED_WASM_DIR || normalized.startsWith(GENERATED_WASM_DIR + "/");
}

// The four rules disabled at base 581146a: frontend/.eslintrc.cjs:28-32.
export const RATCHET_RULES = [
  "@typescript-eslint/no-explicit-any",
  "@typescript-eslint/no-unused-vars",
  "react-hooks/exhaustive-deps",
  "react/no-unescaped-entities",
];

export function findRepoRoot(start) {
  let dir = resolve(start);
  for (let i = 0; i < 12; i++) {
    if (existsSync(join(dir, "Cargo.toml")) && existsSync(join(dir, "frontend", "package.json"))) {
      return dir;
    }
    const parent = dirname(dir);
    if (parent === dir) break;
    dir = parent;
  }
  throw new Error("could not locate repo root (Cargo.toml + frontend/package.json not found)");
}

function normalizeFile(filePath, root, frontendDir) {
  let file = filePath;
  const absRoot = resolve(root);
  if (file.startsWith(absRoot + sep) || file.startsWith(absRoot + "/")) {
    file = file.slice(absRoot.length + 1);
  } else {
    const absFrontend = resolve(frontendDir);
    if (file.startsWith(absFrontend + sep)) file = "frontend/" + file.slice(absFrontend.length + 1);
  }
  return file.split("\\").join("/");
}

/** Parse ESLint JSON output into Map<"file|rule", count>. */
export function parseEslintJson(raw, root, frontendDir = join(root, "frontend")) {
  const results = typeof raw === "string" ? JSON.parse(raw) : raw;
  if (!Array.isArray(results)) throw new Error("eslint JSON must be an array of file results");
  const counts = new Map();
  let total = 0;
  for (const result of results) {
    if (!result || typeof result.filePath !== "string") continue;
    const file = normalizeFile(result.filePath, root, frontendDir);
    if (isGeneratedWasmFile(file)) continue;
    for (const message of result.messages ?? []) {
      const rule = typeof message.ruleId === "string" && message.ruleId ? message.ruleId : "<fatal>";
      const key = `${file}|${rule}`;
      counts.set(key, (counts.get(key) ?? 0) + 1);
      total += 1;
    }
  }
  return { counts, total };
}

function listSourceFiles(dir, base = dir) {
  const out = [];
  if (!existsSync(dir)) return out;
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const full = join(dir, entry.name);
    if (entry.isDirectory()) out.push(...listSourceFiles(full, base));
    else if (/\.(?:[cm]?ts|tsx)$/.test(entry.name)) {
      out.push(relative(base, full).split(sep).join("/"));
    }
  }
  return out.sort();
}

/**
 * Count inline eslint-disable directives that suppress any ratchet rule.
 * Blanket `eslint-disable` (with no rule list) counts against every
 * ratchet rule, so a generic comment cannot silence no-explicit-any.
 */
export function scanInlineDisables(root) {
  const srcDir = join(root, "frontend", "src");
  const counts = new Map();
  let total = 0;
  const blockRe = /\/\*\s*eslint-disable(?:-next-line|-line)?\b([\s\S]*?)\*\//g;
  for (const rel of listSourceFiles(srcDir)) {
    const file = `frontend/src/${rel}`;
    if (isGeneratedWasmFile(file)) continue;
    const text = readFileSync(join(srcDir, rel), "utf8");
    const directives = [];
    for (const m of text.matchAll(/\/\/[^\n]*eslint-disable(?:-next-line|-line)?\b([^\n]*)/g)) {
      directives.push(m[1] ?? "");
    }
    for (const m of text.matchAll(blockRe)) directives.push(m[1] ?? "");
    for (const rest of directives) {
      const cleaned = rest.replace(/--.*$/, "").trim();
      const mentioned = RATCHET_RULES.filter((rule) => cleaned.includes(rule));
      const rules = mentioned.length > 0 ? mentioned : cleaned === "" ? RATCHET_RULES : [];
      for (const rule of rules) {
        const key = `${file}|disable:${rule}`;
        counts.set(key, (counts.get(key) ?? 0) + 1);
        total += 1;
      }
    }
  }
  return { counts, total };
}

/** Merge ESLint message counts with inline-disable counts. */
export function gatherDebt(eslintJson, root, frontendDir = join(root, "frontend")) {
  const lint = parseEslintJson(eslintJson, root, frontendDir);
  const disables = scanInlineDisables(root);
  const counts = new Map(lint.counts);
  for (const [key, count] of disables.counts) {
    counts.set(key, (counts.get(key) ?? 0) + count);
  }
  return { counts, lintTotal: lint.total, disableTotal: disables.total, total: lint.total + disables.total };
}

export function loadBaseline(root) {
  const path = join(root, BASELINE_REL);
  if (!existsSync(path)) return { present: false, data: null, parseError: null };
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
    const where = `entries[${index}]${entry && entry.file ? ` (${entry.file}:${entry.rule ?? "?"})` : ""}`;
    if (!entry || typeof entry !== "object") {
      problems.push(`${where}: entry must be an object`);
      return;
    }
    for (const field of ["file", "rule", "owner", "reason"]) {
      if (typeof entry[field] !== "string" || entry[field].trim() === "") {
        problems.push(`${where}: missing/empty ${field}`);
      } else if (/^TODO$/i.test(entry[field].trim())) {
        problems.push(`${where}: ${field} must not be a TODO placeholder`);
      }
    }
    if (typeof entry.rule === "string" && entry.rule === "<fatal>") {
      problems.push(`${where}: <fatal> parse errors cannot be baselined`);
    }
    if (typeof entry.rule === "string" && entry.rule.startsWith("disable:") && !RATCHET_RULES.includes(entry.rule.slice("disable:".length))) {
      problems.push(`${where}: disable rule ${JSON.stringify(entry.rule)} is not a ratchet rule`);
    }
    if (!Number.isInteger(entry.max) || entry.max < 1) {
      problems.push(`${where}: max must be a positive integer`);
    }
    if (typeof entry.file === "string" && typeof entry.rule === "string") {
      const key = `${entry.file}|${entry.rule}`;
      if (seen.has(key)) problems.push(`${where}: duplicate baseline entry`);
      seen.add(key);
    }
  });
  return problems;
}

export function ratchet(counts, baselineEntries) {
  const byKey = new Map((baselineEntries ?? []).map((e) => [`${e.file}|${e.rule}`, e]));
  const newPairs = [];
  const increased = [];
  const known = [];
  const currentKeys = new Set();
  for (const [key, count] of [...counts.entries()].sort((a, b) => a[0].localeCompare(b[0]))) {
    currentKeys.add(key);
    const entry = byKey.get(key);
    if (!entry) newPairs.push({ key, count });
    else if (count > entry.max) increased.push({ key, count, max: entry.max, owner: entry.owner });
    else known.push({ key, count, max: entry.max });
  }
  const orphans = (baselineEntries ?? []).filter((e) => !currentKeys.has(`${e.file}|${e.rule}`));
  return {
    status: newPairs.length === 0 && increased.length === 0 ? "ok" : "violation",
    newPairs,
    increased,
    known,
    orphans,
  };
}

export function runEslint(root) {
  const frontendDir = join(root, "frontend");
  const bin = join(frontendDir, "node_modules", ".bin", "eslint");
  if (!existsSync(bin)) {
    return { error: `eslint binary missing at ${bin} (run npm ci in frontend/)` };
  }
  const args = ["src", "--format", "json"];
  for (const rule of RATCHET_RULES) args.push("--rule", `${rule}: error`);
  const res = spawnSync(bin, args, {
    cwd: frontendDir,
    encoding: "utf8",
    maxBuffer: 1024 * 1024 * 128,
  });
  if (res.error) return { error: `cannot spawn eslint: ${res.error.message}` };
  if (res.status !== 0 && res.status !== 1) {
    return { error: `eslint failed with exit ${res.status ?? "signal"}\n${String(res.stderr ?? "").slice(-2000)}` };
  }
  try {
    const parsed = JSON.parse(res.stdout ?? "");
    return { raw: parsed };
  } catch {
    return { error: `eslint produced no JSON (exit ${res.status}): ${String(res.stderr ?? "").slice(-2000)}` };
  }
}

function seedBaseline(root, counts) {
  const entries = [...counts.entries()]
    .sort((a, b) => a[0].localeCompare(b[0]))
    .map(([key, count]) => {
      const [file, rule] = key.split("|");
      return {
        file,
        rule,
        max: count,
        owner: "quality",
        reason: `pre-existing ${rule} violation at TASK-736 baseline (base e03ba7c); shrink-only no-new-debt ratchet`,
      };
    });
  const data = {
    schema_version: 1,
    task: "TASK-736",
    method:
      "per-file/per-rule counts from eslint src --format json with the four re-enabled rules forced to error, plus inline eslint-disable directives naming those rules (disable:<rule>). owner=quality (functional owner at TASK-736); every entry is shrink-only: new file/rule pairs and count growth fail.",
    entries,
  };
  writeFileSync(join(root, BASELINE_REL), JSON.stringify(data, null, 2) + "\n");
  return data;
}

function main(argv) {
  const args = argv.slice(2);
  const pick = (flag) => {
    const i = args.indexOf(flag);
    return i >= 0 ? args[i + 1] : null;
  };
  const root = pick("--root") ? resolve(pick("--root")) : findRepoRoot(process.cwd());
  const input = pick("--input");
  let eslintJson;
  if (input) {
    const path = resolve(input);
    if (!existsSync(path)) {
      console.error(`eslint-ratchet: input not found: ${input}`);
      return 2;
    }
    eslintJson = JSON.parse(readFileSync(path, "utf8"));
  } else {
    const run = runEslint(root);
    if (run.error) {
      console.error(`eslint-ratchet: ${run.error}`);
      return 1;
    }
    eslintJson = run.raw;
  }
  const debt = gatherDebt(eslintJson, root);
  if (args.includes("--seed")) {
    const seeded = seedBaseline(root, debt.counts);
    console.log(`eslint-ratchet: seeded baseline with ${seeded.entries.length} entries (${debt.total} violations)`);
    return 0;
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
  const result = ratchet(debt.counts, entries);
  console.log(
    `eslint-ratchet: ${debt.lintTotal} eslint violations + ${debt.disableTotal} inline disable directives = ` +
      `${debt.total} debt in ${debt.counts.size} file/rule pairs; baseline=${entries.length}; ` +
      `known=${result.known.length}; new=${result.newPairs.length}; increased=${result.increased.length}; orphans=${result.orphans.length}`,
  );
  for (const item of result.newPairs) console.log(`  NEW ${item.key} count=${item.count}`);
  for (const item of result.increased) {
    console.log(`  INCREASED ${item.key} count=${item.count} max=${item.max} owner=${item.owner}`);
  }
  for (const entry of result.orphans) {
    console.log(`  ORPHAN (violation absent/shrunk below baseline; remove entry in this change): ${entry.file} ${entry.rule}`);
  }
  for (const p of problems) console.log(`  BASELINE PROBLEM: ${p}`);
  console.log(
    problems.length === 0 && result.status === "ok"
      ? "eslint-ratchet: OK (no new TS lint debt)"
      : `eslint-ratchet: FAIL (${result.newPairs.length} new, ${result.increased.length} increased, ${problems.length} baseline problems)`,
  );
  return problems.length > 0 || result.status !== "ok" ? 1 : 0;
}

const isEntry =
  typeof process.argv[1] === "string" && resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (isEntry) {
  process.exit(main(process.argv));
}
